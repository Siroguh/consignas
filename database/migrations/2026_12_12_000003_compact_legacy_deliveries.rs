use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        -- A frozen delivery may retry an event under a different batch key.
        CREATE FUNCTION backfill_key(epoch bigint, namespace text, event_key text) RETURNS bytea
        LANGUAGE sql IMMUTABLE STRICT AS $$
            SELECT sha256(convert_to(jsonb_build_array(epoch,namespace,event_key)::text,'UTF8'))
        $$;
        CREATE TABLE reading_backfill_keys (
            sensor_id bigint NOT NULL REFERENCES sensors(id),
            event_hash bytea NOT NULL,
            payload_hash bytea NOT NULL,
            starts_at timestamptz NOT NULL,
            PRIMARY KEY(sensor_id,event_hash,payload_hash)
        );
        INSERT INTO reading_backfill_keys
        SELECT r.sensor_id,backfill_key(r.source_epoch_id,r.identity_namespace,r.source_event_key),v.payload_sha256,
            date_bin(interval '5 minutes',v.observed_at,timestamptz 'epoch')
        FROM source_reading_storage s JOIN readings r ON r.source_id=s.source_id
        JOIN reading_variants v ON v.reading_id=r.id
        WHERE (s.mode='five_minute' OR v.id<=s.cursor_id) AND v.observed_at IS NOT NULL ON CONFLICT DO NOTHING;

        CREATE OR REPLACE FUNCTION guard_ingestion_batch() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            IF TG_OP='INSERT' THEN
                IF NEW.sealed_at IS NOT NULL THEN
                    RAISE EXCEPTION 'Build the batch before sealing its receipt' USING ERRCODE='23514';
                END IF;
                RETURN NEW;
            END IF;
            IF TG_OP='DELETE' OR OLD.sealed_at IS NOT NULL THEN
                RAISE EXCEPTION 'An ingestion receipt cannot be changed or removed' USING ERRCODE='23514';
            END IF;
            IF NEW.sealed_at IS NULL THEN RETURN NEW; END IF;
            IF NOT EXISTS (SELECT 1 FROM ingestion_work WHERE batch_id=NEW.id AND state='pending') THEN
                RAISE EXCEPTION 'A receipt requires durable pending work' USING ERRCODE='23514';
            END IF;
            IF NEW.receipt @> '{"compacted":true,"window_backfill":true}' AND NEW.payload=convert_to('{}','UTF8')
                AND NEW.receipt->>'retention'='five-minute-sample-mean-v1'
                AND (NEW.receipt->>'item_count')::int=NEW.item_count
                AND NEW.receipt->>'payload_sha256'=encode(NEW.payload_sha256,'hex')
                AND jsonb_typeof(NEW.receipt->'review_required')='boolean'
                AND EXISTS (SELECT 1 FROM source_reading_storage WHERE source_id=NEW.source_id AND mode='five_minute')
                AND NOT EXISTS (SELECT 1 FROM ingestion_batch_items WHERE batch_id=NEW.id)
            THEN RETURN NEW; END IF;
            IF NOT (SELECT count(*)=NEW.item_count AND min(ordinal)=0 AND max(ordinal)=NEW.item_count-1
                    FROM ingestion_batch_items WHERE batch_id=NEW.id) THEN
                RAISE EXCEPTION 'The receipt must account for every batch ordinal' USING ERRCODE='23514';
            END IF;
            RETURN NEW;
        END;
        $$;

        -- Old sealed evaluations retain their original evidence identifiers, never a fictitious mean.
        ALTER TABLE deviation_run_references ADD COLUMN compacted_evidence jsonb;
        ALTER TABLE deviation_run_references DROP CONSTRAINT deviation_run_references_check;
        ALTER TABLE deviation_run_references ADD CONSTRAINT deviation_run_references_check CHECK
            (num_nonnulls(portion_id,plan_revision_id,step_id,rule_id,mapping_revision_id,variant_id,observation_id,
                movement_revision_id,production_command_id,identity_resolution_id,lot_revision_id,summary_id,compacted_evidence)=1);
        UPDATE source_reading_storage SET prune_cursor_id=0, prune_prepared_at=NULL, pruned_at=NULL
            WHERE mode='five_minute';
    "#).unprepared().await?;
    Ok(())
}
