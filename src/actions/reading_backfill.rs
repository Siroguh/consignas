use laravel::db;
use laravel::time::Timestamp;
use serde_json::json;

#[derive(db::FromRow)]
struct Sample {
    sensor_id: i64,
    identity_namespace: String,
    raw_state: String,
    raw_unit: Option<String>,
    metric: String,
    observed_at: Timestamp,
}

pub async fn apply(source: i64, batch: i64) -> laravel::Result<()> {
    let rows = db::query!(
        "SELECT r.sensor_id,r.identity_namespace,v.raw_state,v.raw_unit,s.metric,v.observed_at
        FROM reading_variants v JOIN readings r ON r.id=v.reading_id JOIN sensors s ON s.id=r.sensor_id
        WHERE v.first_batch_id={batch} AND v.observed_at IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM reading_variants other WHERE other.reading_id=r.id AND other.id<>v.id)"
    )
    .select_as::<Sample>()
    .await?;
    let samples = rows.into_iter().map(|row| {
        let unit = if row.metric == "temperature" { "°C" } else { "%" };
        let value = (row.raw_unit.as_deref() == Some(unit))
            .then(|| super::observation_numeric::parse(row.raw_state.trim()).ok()).flatten();
        json!({"sensor_id":row.sensor_id,"lane":if row.identity_namespace == "ha-report-v1" {"live"} else {"history"},
            "observed_at":row.observed_at,"value":value})
    }).collect::<Vec<_>>();
    let samples = serde_json::to_value(samples)?;
    let now = laravel::now();
    // Frozen deliveries extend the compacted prefix; complete summaries remain authoritative...
    let changed = db::query!("WITH samples AS (
        SELECT *,date_bin(interval '5 minutes',observed_at,timestamptz '1970-01-01 00:00:00+00') AS starts_at
        FROM jsonb_to_recordset({samples}::jsonb) AS s(sensor_id bigint,lane text,observed_at timestamptz,value numeric)
    ), preferred AS (
        SELECT * FROM samples s WHERE lane='live' OR NOT EXISTS(
            SELECT 1 FROM samples live WHERE live.sensor_id=s.sensor_id AND live.starts_at=s.starts_at AND live.lane='live')
    ) INSERT INTO sensor_reading_windows(sensor_id,starts_at,sample_count,numeric_count,value_sum,minimum,maximum,
        first_observed_at,last_observed_at,origin,lane,generated_at)
    SELECT sensor_id,starts_at,count(*),count(value),COALESCE(sum(value),0),min(value),max(value),
        min(observed_at),max(observed_at),'legacy_compaction',lane,{now} FROM preferred p
        WHERE NOT EXISTS(SELECT 1 FROM reading_window_reviews r WHERE r.sensor_id=p.sensor_id AND r.starts_at=p.starts_at)
        GROUP BY sensor_id,starts_at,lane ORDER BY sensor_id,starts_at
    ON CONFLICT(sensor_id,starts_at) DO UPDATE SET
        sample_count=EXCLUDED.sample_count+CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN sensor_reading_windows.sample_count ELSE 0 END,
        numeric_count=EXCLUDED.numeric_count+CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN sensor_reading_windows.numeric_count ELSE 0 END,
        value_sum=EXCLUDED.value_sum+CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN sensor_reading_windows.value_sum ELSE 0 END,
        minimum=CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN LEAST(sensor_reading_windows.minimum,EXCLUDED.minimum) ELSE EXCLUDED.minimum END,
        maximum=CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN GREATEST(sensor_reading_windows.maximum,EXCLUDED.maximum) ELSE EXCLUDED.maximum END,
        first_observed_at=CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN LEAST(sensor_reading_windows.first_observed_at,EXCLUDED.first_observed_at) ELSE EXCLUDED.first_observed_at END,
        last_observed_at=CASE WHEN sensor_reading_windows.lane=EXCLUDED.lane THEN GREATEST(sensor_reading_windows.last_observed_at,EXCLUDED.last_observed_at) ELSE EXCLUDED.last_observed_at END,
        lane=EXCLUDED.lane,origin=EXCLUDED.origin,generated_at=EXCLUDED.generated_at,revision=sensor_reading_windows.revision+1
    WHERE NOT sensor_reading_windows.reviewed AND NOT sensor_reading_windows.conflicted AND (
        (sensor_reading_windows.origin='legacy_compaction' AND sensor_reading_windows.lane=EXCLUDED.lane)
        OR (sensor_reading_windows.lane='history' AND EXCLUDED.lane='live'))").insert().await?;
    let conflicts = db::query!(
        "INSERT INTO reading_window_reviews(sensor_id,starts_at)
        SELECT DISTINCT r.sensor_id,date_bin(interval '5 minutes',v.observed_at,timestamptz '1970-01-01 00:00:00+00')
        FROM ingestion_batch_items i JOIN readings r ON r.id=i.reading_id JOIN reading_variants v ON v.reading_id=r.id
        WHERE i.batch_id={batch} AND i.disposition='conflict' AND v.observed_at IS NOT NULL
        ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    let disputed = db::query!("UPDATE sensor_reading_windows w SET conflicted=true,reviewed=true,revision=revision+1
        WHERE NOT w.conflicted AND EXISTS(SELECT 1 FROM ingestion_batch_items i
            JOIN readings r ON r.id=i.reading_id JOIN reading_variants v ON v.reading_id=r.id
            WHERE i.batch_id={batch} AND i.disposition='conflict' AND r.source_id={source}
            AND r.sensor_id=w.sensor_id AND date_bin(interval '5 minutes',v.observed_at,timestamptz '1970-01-01 00:00:00+00')=w.starts_at)")
        .update().await?;
    if changed.rows_affected() > 0 || conflicts.rows_affected() > 0 || disputed > 0 {
        db::query!("UPDATE deviation_generation SET generation=generation+1 WHERE id=1")
            .update()
            .await?;
    }
    let review = db::query!(
        "SELECT EXISTS(SELECT 1 FROM ingestion_batch_items WHERE batch_id={batch}
        AND disposition IN ('conflict','quarantined'))"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(true);
    let state = if review { "blocked" } else { "completed" };
    let completed: Option<Timestamp> = (!review).then(|| now.clone().into());
    let error = review.then_some("backfill_items_require_review");
    db::query!(
        "UPDATE ingestion_work SET state={state},completed_at={completed},last_error={error},leased_until=NULL
        WHERE batch_id={batch}"
    )
    .update()
    .await?;
    Ok(())
}
