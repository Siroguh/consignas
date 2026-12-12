use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

#[derive(db::FromRow)]
struct Progress {
    cursor_id: i64,
    through_id: i64,
    mode: String,
}

pub async fn begin(source: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("SELECT id FROM sources WHERE id={source} AND archived_at IS NULL FOR UPDATE")
            .scalar::<i64>().await?.or_abort(404)?;
        let now=laravel::now();
        let inserted=db::query!("INSERT INTO source_reading_storage(source_id,mode,through_id,started_at)
            VALUES ({source},'compacting',COALESCE((SELECT max(v.id) FROM reading_variants v
                JOIN readings r ON r.id=v.reading_id WHERE r.source_id={source}),0),{now})
            ON CONFLICT(source_id) DO NOTHING").insert().await?;
        if inserted.rows_affected()>0 {
            db::query!("UPDATE deviation_generation SET generation=generation+1 WHERE id=1").update().await?;
            db::query!("WITH affected AS (
                SELECT reading_id FROM observation_versions WHERE source_id={source} AND revision>1
                UNION SELECT d.left_reading_id FROM report_identity_resolutions d JOIN sensors s ON s.id=d.sensor_id WHERE s.source_id={source}
                UNION SELECT d.right_reading_id FROM report_identity_resolutions d JOIN sensors s ON s.id=d.sensor_id WHERE s.source_id={source}
            ), times AS (
                SELECT r.sensor_id,v.observed_at FROM affected a JOIN readings r ON r.id=a.reading_id JOIN reading_variants v ON v.reading_id=r.id
                UNION SELECT r.sensor_id,o.observed_at FROM affected a JOIN readings r ON r.id=a.reading_id JOIN observation_versions o ON o.reading_id=r.id
            ) INSERT INTO reading_window_reviews(sensor_id,starts_at)
                SELECT DISTINCT sensor_id,date_bin(interval '5 minutes',observed_at,timestamptz '1970-01-01 00:00:00+00')
                FROM times WHERE observed_at IS NOT NULL ON CONFLICT DO NOTHING").insert().await?;
            db::query!("INSERT INTO reading_compaction_live_windows(sensor_id,starts_at)
                SELECT DISTINCT r.sensor_id,date_bin(interval '5 minutes',CASE WHEN o.id IS NULL THEN v.observed_at ELSE o.observed_at END,timestamptz '1970-01-01 00:00:00+00')
                FROM readings r JOIN reading_variants v ON v.reading_id=r.id
                LEFT JOIN LATERAL(SELECT id,observed_at,excluded FROM observation_versions WHERE variant_id=v.id ORDER BY revision DESC LIMIT 1) o ON true
                WHERE r.source_id={source} AND r.identity_namespace='ha-report-v1'
                    AND NOT COALESCE(o.excluded,false) AND (CASE WHEN o.id IS NULL THEN v.observed_at ELSE o.observed_at END) IS NOT NULL
                    AND NOT EXISTS(SELECT 1 FROM effective_report_identity_resolutions d WHERE d.duplicate_reading_id=r.id AND d.applicable)
                ON CONFLICT DO NOTHING").insert().await?;
        }
        Ok(())
    }).await
}

pub async fn aggregate_chunk(source: i64, limit: u32) -> laravel::Result<bool> {
    if limit == 0 || limit > 50_000 {
        return Err(laravel::abort(422));
    }
    db::transaction(async |_| {
        let progress=db::query!("SELECT cursor_id,through_id,mode FROM source_reading_storage
            WHERE source_id={source} FOR UPDATE").select_one_as::<Progress>().await?.or_abort(409)?;
        if progress.mode == "five_minute" { return Ok(false); }
        let take=i64::from(limit);
        let end=db::query!("SELECT max(id) FROM (SELECT v.id FROM reading_variants v JOIN readings r ON r.id=v.reading_id
            WHERE r.source_id={source} AND v.id>{progress.cursor_id} AND v.id<={progress.through_id}
            ORDER BY v.id LIMIT {take}) page").scalar::<Option<i64>>().await?.flatten();
        let now=laravel::now();
        let Some(end)=end else {
            db::query!("UPDATE source_reading_storage SET mode='five_minute',completed_at={now} WHERE source_id={source}")
                .update().await?;
            db::query!("UPDATE ingestion_work w SET state='completed',completed_at={now},leased_until=NULL,last_error=NULL
                FROM ingestion_batches b WHERE b.id=w.batch_id AND b.source_id={source}
                AND w.state IN ('pending','running','retry') AND NOT EXISTS(
                    SELECT 1 FROM ingestion_batch_items i WHERE i.batch_id=b.id AND i.disposition IN ('conflict','quarantined'))")
                .update().await?;
            db::query!("UPDATE deviation_generation SET generation=generation+1 WHERE id=1").update().await?;
            return Ok(false);
        };
        db::query!("INSERT INTO reading_backfill_keys(sensor_id,event_hash,payload_hash,starts_at)
            SELECT r.sensor_id,backfill_key(r.source_epoch_id,r.identity_namespace,r.source_event_key),v.payload_sha256,
                date_bin(interval '5 minutes',v.observed_at,timestamptz 'epoch')
            FROM reading_variants v JOIN readings r ON r.id=v.reading_id
            WHERE r.source_id={source} AND v.id>{progress.cursor_id} AND v.id<={end} AND v.observed_at IS NOT NULL
            ON CONFLICT DO NOTHING").insert().await?;
        db::query!("WITH evidence AS MATERIALIZED (
            SELECT r.sensor_id,v.id,CASE WHEN o.id IS NOT NULL THEN o.observed_at ELSE v.observed_at END AS observed_at,
                CASE WHEN o.id IS NOT NULL THEN o.numeric_value
                    WHEN length(btrim(v.raw_state))<=100 AND btrim(v.raw_state) ~ '^[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]{{1,3}})?$'
                    THEN btrim(v.raw_state)::numeric END AS value,
                CASE WHEN o.id IS NOT NULL THEN o.unit ELSE v.raw_unit END AS unit,
                s.metric,r.identity_namespace,COALESCE(o.revision>1,false) AS reviewed,COALESCE(o.quality='disputed',false) AS disputed,
                EXISTS(SELECT 1 FROM reading_variants other WHERE other.reading_id=r.id AND other.id<>v.id
                    AND NOT COALESCE((SELECT excluded FROM observation_versions WHERE variant_id=other.id ORDER BY revision DESC LIMIT 1),false)) AS conflicted
            FROM reading_variants v JOIN readings r ON r.id=v.reading_id JOIN sensors s ON s.id=r.sensor_id
            LEFT JOIN LATERAL(SELECT * FROM observation_versions WHERE variant_id=v.id ORDER BY revision DESC LIMIT 1) o ON true
            WHERE r.source_id={source} AND v.id>{progress.cursor_id} AND v.id<={end}
                AND NOT COALESCE(o.excluded,false)
                AND NOT EXISTS(SELECT 1 FROM effective_report_identity_resolutions d WHERE d.duplicate_reading_id=r.id AND d.applicable)
        ), usable AS (
            SELECT *,CASE WHEN NOT disputed AND NOT conflicted AND value NOT IN ('NaN'::numeric,'Infinity'::numeric,'-Infinity'::numeric)
                AND unit=CASE metric WHEN 'temperature' THEN '°C' ELSE '%' END THEN value END AS numeric_value
            FROM evidence e WHERE observed_at IS NOT NULL
                AND (identity_namespace<>'ha-recorder-v1' OR NOT EXISTS(
                    SELECT 1 FROM reading_compaction_live_windows live WHERE live.sensor_id=e.sensor_id
                        AND live.starts_at=date_bin(interval '5 minutes',e.observed_at,timestamptz '1970-01-01 00:00:00+00')))
        )
        INSERT INTO sensor_reading_windows(sensor_id,starts_at,sample_count,numeric_count,value_sum,minimum,maximum,
            first_observed_at,last_observed_at,conflicted,origin,lane,reviewed,generated_at)
        SELECT sensor_id,date_bin(interval '5 minutes',observed_at,timestamptz '1970-01-01 00:00:00+00'),
            count(*),count(numeric_value),COALESCE(sum(numeric_value),0),min(numeric_value),max(numeric_value),
            min(observed_at),max(observed_at),bool_or(conflicted OR disputed),'legacy_compaction',
            CASE WHEN bool_or(identity_namespace='ha-report-v1') THEN 'live' ELSE 'history' END,bool_or(reviewed OR conflicted OR disputed),{now}
        FROM usable GROUP BY sensor_id,date_bin(interval '5 minutes',observed_at,timestamptz '1970-01-01 00:00:00+00')
        ORDER BY sensor_id,date_bin(interval '5 minutes',observed_at,timestamptz '1970-01-01 00:00:00+00')
        ON CONFLICT(sensor_id,starts_at) DO UPDATE SET
            sample_count=sensor_reading_windows.sample_count+EXCLUDED.sample_count,
            numeric_count=sensor_reading_windows.numeric_count+EXCLUDED.numeric_count,
            value_sum=sensor_reading_windows.value_sum+EXCLUDED.value_sum,
            minimum=LEAST(sensor_reading_windows.minimum,EXCLUDED.minimum),
            maximum=GREATEST(sensor_reading_windows.maximum,EXCLUDED.maximum),
            first_observed_at=LEAST(sensor_reading_windows.first_observed_at,EXCLUDED.first_observed_at),
            last_observed_at=GREATEST(sensor_reading_windows.last_observed_at,EXCLUDED.last_observed_at),
            conflicted=sensor_reading_windows.conflicted OR EXCLUDED.conflicted,
            reviewed=sensor_reading_windows.reviewed OR EXCLUDED.reviewed,generated_at=EXCLUDED.generated_at
        WHERE sensor_reading_windows.origin='legacy_compaction'").insert().await?;
        db::query!("UPDATE source_reading_storage SET cursor_id={end} WHERE source_id={source}").update().await?;
        Ok(true)
    }).await
}

pub async fn prepare_pruning(source: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let prepared = db::query!("SELECT prune_prepared_at IS NOT NULL FROM source_reading_storage
            WHERE source_id={source} AND mode='five_minute' FOR UPDATE").scalar::<bool>().await?.or_abort(409)?;
        if prepared { return Ok(()); }
        // A previous pruning pass may have left only part of each window's input...
        let missing = db::query!("WITH retained AS (
            SELECT r.sensor_id,t.start,CASE WHEN r.identity_namespace='ha-report-v1' THEN 'live' ELSE 'history' END AS lane,
                count(*) AS samples FROM readings r JOIN reading_variants v ON v.reading_id=r.id
            JOIN ingestion_batches b ON b.id=v.first_batch_id
            LEFT JOIN LATERAL (SELECT observed_at,excluded FROM observation_versions WHERE variant_id=v.id
                ORDER BY revision DESC LIMIT 1) o ON true
            CROSS JOIN LATERAL (SELECT date_bin(interval '5 minutes',CASE WHEN o.excluded IS NULL THEN v.observed_at
                ELSE o.observed_at END,timestamptz 'epoch') AS start) t
            WHERE r.source_id={source} AND NOT COALESCE(o.excluded,false) AND t.start IS NOT NULL
            AND NOT (COALESCE(b.receipt->>'window_backfill'='true',false) AND EXISTS(
                SELECT 1 FROM reading_window_reviews w WHERE w.sensor_id=r.sensor_id AND w.starts_at=t.start))
            AND NOT EXISTS(SELECT 1 FROM effective_report_identity_resolutions d WHERE d.duplicate_reading_id=r.id AND d.applicable)
            GROUP BY r.sensor_id,t.start,3
        ) SELECT EXISTS(SELECT 1 FROM retained r LEFT JOIN sensor_reading_windows w ON w.sensor_id=r.sensor_id AND w.starts_at=r.start
            WHERE w.id IS NULL OR (r.lane='live' AND w.lane='history') OR
                (w.origin='legacy_compaction' AND w.lane=r.lane AND w.sample_count<r.samples))")
            .scalar::<bool>().await?.unwrap_or(true);
        if missing { return Err(laravel::abort(409)); }
        db::query!("ALTER TABLE deviation_run_references DISABLE TRIGGER deviation_references_immutable").statement().await?;
        db::query!("UPDATE deviation_run_references d SET compacted_evidence=jsonb_strip_nulls(jsonb_build_object(
            'variant_id',variant_id,'observation_id',observation_id,'identity_resolution_id',identity_resolution_id)),
            variant_id=NULL,observation_id=NULL,identity_resolution_id=NULL
            WHERE d.variant_id IN (SELECT id FROM reading_variants WHERE source_id={source})
            OR d.observation_id IN (SELECT id FROM observation_versions WHERE source_id={source})
            OR d.identity_resolution_id IN (SELECT a.id FROM report_identity_resolutions a JOIN sensors s ON s.id=a.sensor_id WHERE s.source_id={source})")
            .update().await?;
        db::query!("ALTER TABLE deviation_run_references ENABLE TRIGGER deviation_references_immutable").statement().await?;
        db::query!("ALTER TABLE report_identity_resolutions DISABLE TRIGGER report_identity_immutable").statement().await?;
        db::query!("DELETE FROM report_identity_resolutions WHERE sensor_id IN(SELECT id FROM sensors WHERE source_id={source})").delete().await?;
        db::query!("ALTER TABLE report_identity_resolutions ENABLE TRIGGER report_identity_immutable").statement().await?;
        db::query!("DELETE FROM reading_compaction_kept WHERE source_id={source}").delete().await?;
        db::query!("SET CONSTRAINTS ingestion_batch_sealed IMMEDIATE").statement().await?;
        db::query!("ALTER TABLE ingestion_batches DISABLE TRIGGER ingestion_batch_guard").statement().await?;
        db::query!("UPDATE ingestion_batches b SET receipt=receipt || jsonb_build_object('review_required',true)
            WHERE source_id={source} AND EXISTS(SELECT 1 FROM ingestion_batch_items i WHERE i.batch_id=b.id
                AND i.disposition IN ('conflict','quarantined'))").update().await?;
        db::query!("ALTER TABLE ingestion_batches ENABLE TRIGGER ingestion_batch_guard").statement().await?;
        db::query!("UPDATE ingestion_work w SET state='blocked',last_error='backfill_items_require_review',leased_until=NULL
            FROM ingestion_batches b WHERE b.id=w.batch_id AND b.source_id={source} AND b.receipt->>'review_required'='true'
            AND w.state IN ('pending','retry','running')").update().await?;
        let now=laravel::now();
        db::query!("UPDATE source_reading_storage SET prune_prepared_at={now} WHERE source_id={source}").update().await?;
        Ok(())
    }).await
}

pub async fn prune_chunk(source: i64, limit: u32) -> laravel::Result<bool> {
    if limit == 0 || limit > 50_000 {
        return Err(laravel::abort(422));
    }
    db::transaction(async |_| {
        let cursor=db::query!("SELECT prune_cursor_id FROM source_reading_storage WHERE source_id={source}
            AND mode='five_minute' AND prune_prepared_at IS NOT NULL FOR UPDATE").scalar::<i64>().await?.or_abort(409)?;
        let take=i64::from(limit);
        let ids=db::query!("SELECT id FROM readings WHERE source_id={source} AND id>{cursor} ORDER BY id LIMIT {take}")
            .select_as::<i64>().await?;
        let Some(end)=ids.last().copied() else { return Ok(false); };
        let ids=serde_json::to_value(ids)?;
        db::query!("ALTER TABLE ingestion_batch_items DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE observation_versions DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE reading_variants DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE readings DISABLE TRIGGER USER").statement().await?;
        db::query!("DELETE FROM ingestion_batch_items WHERE reading_id IN (SELECT value::bigint FROM jsonb_array_elements_text({ids}::jsonb))").delete().await?;
        db::query!("DELETE FROM observation_versions WHERE reading_id IN (SELECT value::bigint FROM jsonb_array_elements_text({ids}::jsonb))").delete().await?;
        db::query!("DELETE FROM reading_variants WHERE reading_id IN (SELECT value::bigint FROM jsonb_array_elements_text({ids}::jsonb))").delete().await?;
        db::query!("DELETE FROM readings WHERE id IN (SELECT value::bigint FROM jsonb_array_elements_text({ids}::jsonb))").delete().await?;
        db::query!("ALTER TABLE ingestion_batch_items ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE observation_versions ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE reading_variants ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE readings ENABLE TRIGGER USER").statement().await?;
        db::query!("UPDATE source_reading_storage SET prune_cursor_id={end} WHERE source_id={source}").update().await?;
        Ok(true)
    }).await
}

pub async fn finish_pruning(source: i64) -> laravel::Result<Value> {
    db::transaction(async |_| {
        db::query!("SELECT prune_cursor_id FROM source_reading_storage WHERE source_id={source}
            AND mode='five_minute' AND prune_prepared_at IS NOT NULL FOR UPDATE").scalar::<i64>().await?.or_abort(409)?;
        if db::query!("SELECT EXISTS(SELECT 1 FROM readings WHERE source_id={source})")
            .scalar::<bool>().await?.unwrap_or(true) { return Err(laravel::abort(409)); }
        db::query!("ALTER TABLE ingestion_batch_items DISABLE TRIGGER items_immutable").statement().await?;
        db::query!("DELETE FROM ingestion_batch_items WHERE source_id={source} AND disposition='quarantined'").delete().await?;
        db::query!("ALTER TABLE ingestion_batch_items ENABLE TRIGGER items_immutable").statement().await?;
        db::query!("ALTER TABLE ingestion_batches DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE recovery_receipts DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE ingestion_conflicts DISABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE recovery_conflicts DISABLE TRIGGER USER").statement().await?;
        db::query!("UPDATE ingestion_batches SET payload=convert_to('{{}}','UTF8'),
            receipt=(receipt-'items') || jsonb_build_object('retention','five-minute-sample-mean-v1','compacted',true)
            WHERE source_id={source} AND NOT COALESCE((receipt->>'compacted')::boolean,false)").update().await?;
        db::query!("UPDATE recovery_receipts SET payload=convert_to((convert_from(payload,'UTF8')::jsonb-'batch')::text,'UTF8'),
            receipt=(receipt-'batch') || jsonb_build_object('retention','five-minute-sample-mean-v1','compacted',true)
            WHERE source_id={source} AND NOT COALESCE((receipt->>'compacted')::boolean,false)").update().await?;
        db::query!("UPDATE ingestion_conflicts SET incoming_payload=convert_to('{{}}','UTF8') WHERE batch_id IN
            (SELECT id FROM ingestion_batches WHERE source_id={source})").update().await?;
        db::query!("UPDATE recovery_conflicts SET payload=convert_to('{{}}','UTF8') WHERE receipt_id IN
            (SELECT id FROM recovery_receipts WHERE source_id={source})").update().await?;
        db::query!("ALTER TABLE ingestion_batches ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE recovery_receipts ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE ingestion_conflicts ENABLE TRIGGER USER").statement().await?;
        db::query!("ALTER TABLE recovery_conflicts ENABLE TRIGGER USER").statement().await?;
        let now=laravel::now();
        db::query!("UPDATE source_reading_storage SET pruned_at={now} WHERE source_id={source}").update().await?;
        db::query!("DELETE FROM reading_compaction_live_windows WHERE sensor_id IN(SELECT id FROM sensors WHERE source_id={source})").delete().await?;
        db::query!("SELECT jsonb_build_object('source_id',{source},'window_count',count(*),'sample_count',COALESCE(sum(w.sample_count),0))
            FROM sensor_reading_windows w JOIN sensors s ON s.id=w.sensor_id WHERE s.source_id={source}")
            .scalar::<Value>().await?.or_abort(500)
    }).await
}
