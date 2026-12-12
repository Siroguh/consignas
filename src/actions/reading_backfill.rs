use laravel::db;
use laravel::time::Timestamp;
use serde_json::Value;

pub async fn apply(epoch: i64, items: &Value) -> laravel::Result<bool> {
    let invalid = items
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["observed_at"].is_null());
    let samples = db::query!("WITH incoming AS (
        SELECT DISTINCT ON (sensor_id,namespace,event_key,hash_hex) sensor_id,
            backfill_key({epoch},namespace,event_key) AS event_hash,decode(hash_hex,'hex') AS payload_hash,
            CASE WHEN namespace='ha-report-v1' THEN 'live' ELSE 'history' END AS lane,
            observed_at,value,date_bin(interval '5 minutes',observed_at,timestamptz 'epoch') AS starts_at
        FROM jsonb_to_recordset({items}::jsonb) i(sensor_id bigint,namespace text,event_key text,
            hash_hex text,observed_at timestamptz,value text) WHERE observed_at IS NOT NULL
    ), fresh AS (
        INSERT INTO reading_backfill_keys(sensor_id,event_hash,payload_hash,starts_at)
        SELECT sensor_id,event_hash,payload_hash,starts_at FROM incoming ON CONFLICT DO NOTHING RETURNING *
    ) SELECT COALESCE(jsonb_agg(jsonb_build_object('sensor_id',sensor_id,'observed_at',i.observed_at,
        'value',i.value,'lane',i.lane)),'[]'::jsonb) FROM fresh JOIN incoming i USING(sensor_id,event_hash,payload_hash)")
        .scalar::<Value>().await?.unwrap();
    let disputes = db::query!("WITH conflicts AS (
        SELECT DISTINCT k.sensor_id,k.starts_at,i.namespace FROM jsonb_to_recordset({items}::jsonb)
            i(sensor_id bigint,namespace text,event_key text)
        JOIN reading_backfill_keys k ON k.sensor_id=i.sensor_id AND k.event_hash=backfill_key({epoch},i.namespace,i.event_key)
        WHERE EXISTS(SELECT 1 FROM reading_backfill_keys other WHERE other.sensor_id=k.sensor_id
            AND other.event_hash=k.event_hash AND other.payload_hash<>k.payload_hash)
    ), affected AS (
        SELECT DISTINCT c.sensor_id,c.starts_at FROM conflicts c
        LEFT JOIN sensor_reading_windows w USING(sensor_id,starts_at)
        WHERE w.id IS NULL OR (w.origin='legacy_compaction' AND NOT w.reviewed
            AND (w.lane='history' OR c.namespace='ha-report-v1'))
    ), reviewed AS (
        INSERT INTO reading_window_reviews SELECT * FROM affected ON CONFLICT DO NOTHING
    ), disputed AS (
        UPDATE sensor_reading_windows w SET conflicted=true,reviewed=true,revision=revision+1
        FROM affected a WHERE w.sensor_id=a.sensor_id AND w.starts_at=a.starts_at AND NOT w.conflicted
    ) SELECT EXISTS(SELECT 1 FROM conflicts)").scalar::<bool>().await?.unwrap_or(true);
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
    if changed.rows_affected() > 0 || disputes {
        db::query!("UPDATE deviation_generation SET generation=generation+1 WHERE id=1")
            .update()
            .await?;
    }
    Ok(invalid || disputes)
}

pub async fn complete(batch: i64, review: bool) -> laravel::Result<()> {
    let now = laravel::now();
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
