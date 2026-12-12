use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        LOCK TABLE sources, capture_events, ingestion_batches, sensor_reading_windows IN ACCESS EXCLUSIVE MODE;
        DO $$ BEGIN
            IF EXISTS (SELECT FROM lots l WHERE NOT EXISTS (SELECT FROM lot_intakes i WHERE i.lot_id=l.id))
                OR EXISTS (SELECT FROM readings) OR EXISTS (SELECT FROM ingestion_batch_items)
                OR EXISTS (SELECT FROM ingestion_work WHERE state <> 'completed')
                OR EXISTS (SELECT FROM reading_window_reviews)
                OR EXISTS (SELECT FROM sensor_reading_windows WHERE reviewed OR conflicted)
                OR EXISTS (SELECT FROM deviation_run_references WHERE num_nonnulls(variant_id,observation_id,identity_resolution_id)>0)
            THEN RAISE EXCEPTION 'Unresolved readings or evaluation evidence'; END IF;
        END $$;

        ALTER TABLE sensor_mapping_intervals ALTER COLUMN starts_at DROP NOT NULL;
        ALTER TABLE sensor_mapping_intervals DISABLE TRIGGER sensor_mapping_intervals_immutable;
        UPDATE sensor_mapping_intervals i SET starts_at=NULL FROM effective_sensor_locations e
            WHERE i.id=e.id AND e.starts_at IS NULL;
        ALTER TABLE sensor_mapping_intervals ENABLE TRIGGER sensor_mapping_intervals_immutable;
        DROP VIEW effective_sensor_locations;

        ALTER TABLE capture_events ADD COLUMN payload_sha256 bytea;
        ALTER TABLE capture_events DISABLE TRIGGER capture_events_immutable;
        UPDATE capture_events e SET payload_sha256=r.payload_sha256 FROM recovery_receipts r WHERE r.capture_event_id=e.id;
        ALTER TABLE capture_events ENABLE TRIGGER capture_events_immutable;
        ALTER TABLE capture_events ALTER COLUMN payload_sha256 SET NOT NULL;
        ALTER TABLE deviation_run_references DROP COLUMN variant_id, DROP COLUMN observation_id, DROP COLUMN identity_resolution_id;
        ALTER TABLE deviation_run_references ADD CHECK (num_nonnulls(portion_id,plan_revision_id,step_id,rule_id,
            mapping_revision_id,movement_revision_id,production_command_id,lot_revision_id,summary_id,compacted_evidence)=1);

        DROP VIEW effective_report_identity_resolutions, current_report_identity_resolutions;
        DROP TABLE recovery_conflicts, recovery_receipts, history_page_batches, history_pages, history_imports,
            reading_backfill_keys, reading_compaction_kept, reading_compaction_live_windows, reading_window_reviews,
            source_reading_storage, report_identity_resolutions, observation_versions, ingestion_batch_items,
            ingestion_work, ingestion_conflicts, reading_variants, readings, ingestion_batches;
        DROP FUNCTION backfill_key(bigint,text,text), guard_history_page(), guard_history_page_batch(),
            require_history_page_sealed(), guard_report_identity_resolution(), valid_report_identity_link(bigint,bigint,bigint,bigint),
            create_ingestion_work(), guard_ingestion_batch(), require_ingestion_batch_sealed(), guard_ingestion_child(),
            require_evidence_in_receipt(), guard_ingestion_work();
        ALTER TABLE source_epochs DROP COLUMN identity_contract;
        ALTER TABLE actors DROP COLUMN user_id;
        ALTER TABLE actors ADD CHECK ((kind='integration') = (source_id IS NOT NULL));
        DROP TABLE sessions, users;
        DROP TRIGGER plan_version_edit_scope ON plan_versions;
        DROP FUNCTION guard_plan_edit_scope();
        ALTER TABLE plan_versions DROP COLUMN editing, DROP COLUMN edit_revision;

        CREATE OR REPLACE FUNCTION guard_plan_version() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE actual_count INTEGER;
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.published_at IS NOT NULL OR NEW.used_at IS NOT NULL
                    OR (NEW.previous_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM plan_versions WHERE id=NEW.previous_id AND published_at IS NOT NULL)) THEN
                    RAISE EXCEPTION 'Invalid initial publication' USING ERRCODE='23514';
                END IF;
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' THEN
                RAISE EXCEPTION 'Plan versions cannot be removed' USING ERRCODE='23514';
            END IF;
            IF OLD.used_at IS NULL AND NEW.used_at IS NOT NULL
                AND (to_jsonb(NEW)-'used_at'-'previous_revision')=(to_jsonb(OLD)-'used_at'-'previous_revision') THEN
                RETURN NEW;
            END IF;
            IF OLD.published_at IS NOT NULL OR (to_jsonb(NEW)-'published_at'-'previous_revision') IS DISTINCT FROM (to_jsonb(OLD)-'published_at'-'previous_revision') THEN
                RAISE EXCEPTION 'Invalid publication' USING ERRCODE='23514';
            END IF;
            IF NEW.published_at IS NOT NULL THEN
                SELECT count(*) INTO actual_count FROM plan_steps WHERE version_id=NEW.id;
                IF actual_count <> NEW.step_count OR EXISTS(SELECT 1 FROM plan_steps s WHERE s.version_id=NEW.id AND (
                    s.position > NEW.step_count OR ((s.position=NEW.step_count) <> (s.duration_days IS NULL))
                    OR s.rule_count <> (SELECT count(*) FROM plan_deviation_rules r WHERE r.step_id=s.id)
                    OR NOT EXISTS(SELECT 1 FROM plan_deviation_rules r WHERE r.step_id=s.id AND metric='temperature')
                    OR NOT EXISTS(SELECT 1 FROM plan_deviation_rules r WHERE r.step_id=s.id AND metric='humidity')
                    OR EXISTS(SELECT 1 FROM plan_deviation_rules r WHERE r.step_id=s.id AND position>s.rule_count))) THEN
                    RAISE EXCEPTION 'Incomplete plan definition' USING ERRCODE='23514';
                END IF;
            END IF;
            RETURN NEW;
        END; $$;

        CREATE OR REPLACE FUNCTION require_plan_published() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            IF EXISTS(SELECT 1 FROM plan_versions WHERE id=NEW.id AND published_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit an unfinished plan change' USING ERRCODE='23514';
            END IF;
            RETURN NULL;
        END; $$;
        CREATE OR REPLACE FUNCTION guard_plan_child() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE v plan_versions; target BIGINT;
        BEGIN
            target := CASE WHEN TG_OP='DELETE' THEN OLD.version_id ELSE NEW.version_id END;
            SELECT * INTO v FROM plan_versions WHERE id=target FOR UPDATE;
            IF NOT FOUND OR v.used_at IS NOT NULL OR v.published_at IS NOT NULL
                OR (TG_OP='UPDATE' AND NEW.version_id<>OLD.version_id) THEN
                RAISE EXCEPTION 'Plan content is protected' USING ERRCODE='23514';
            END IF;
            IF TG_OP='DELETE' THEN RETURN OLD; END IF;
            RETURN NEW;
        END; $$;
        DROP TRIGGER chamber_plan_invalidation ON chamber_plan_revisions;
        DROP TRIGGER sensor_mapping_invalidation ON sensor_mapping_revisions;
        DROP FUNCTION invalidate_chamber_plan(), invalidate_sensor_mapping();
        DROP TABLE work_requests;
        DROP FUNCTION guard_work_request();
        ALTER TABLE movement_revisions DROP CONSTRAINT replay_input_and_root,
            ALTER COLUMN input_portion_id SET NOT NULL, ALTER COLUMN root_command_id SET NOT NULL;

        CREATE OR REPLACE FUNCTION check_movement_correction() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE correction movement_revisions; original lot_portions; replaced BIGINT; output_count INTEGER;
        BEGIN
            IF NEW.kind <> 'correct_movement' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO correction FROM movement_revisions WHERE command_id = NEW.id;
            IF NOT FOUND OR NOT EXISTS (SELECT 1 FROM production_commands WHERE id = correction.movement_id AND kind = 'move' AND sealed_at IS NOT NULL) THEN
                RAISE EXCEPTION 'A correction must identify a sealed movement' USING ERRCODE = '23514';
            END IF;
            SELECT * INTO original FROM lot_portions WHERE id = correction.input_portion_id;
            IF NOT EXISTS (SELECT 1 FROM portion_consumptions x JOIN lot_portions p ON p.id = x.portion_id
                WHERE x.command_id = correction.movement_id AND p.lot_id = original.lot_id)
                OR correction.occurred_on <> NEW.occurred_on
                OR (NOT EXISTS (SELECT 1 FROM production_commands root
                    WHERE root.id = correction.root_command_id AND root.kind = 'correct_movement'
                        AND root.actor_id = NEW.actor_id AND root.reason = NEW.reason)) THEN
                RAISE EXCEPTION 'Replay must preserve lot, date and attributed root command' USING ERRCODE = '23514';
            END IF;
            IF correction.previous_id IS NULL THEN replaced := correction.movement_id;
            ELSE SELECT command_id INTO replaced FROM movement_revisions WHERE id = correction.previous_id; END IF;
            IF EXISTS (SELECT 1 FROM lot_portions p WHERE p.command_id = replaced AND NOT EXISTS (
                SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id
            )) OR EXISTS (SELECT 1 FROM portion_consumptions c JOIN lot_portions p ON p.id = c.portion_id
                WHERE c.command_id = NEW.id AND p.command_id <> replaced AND p.id <> original.id) THEN
                RAISE EXCEPTION 'A correction must retire its predecessor leaves and consume only its declared input' USING ERRCODE = '23514';
            END IF;
            SELECT count(*) INTO output_count FROM lot_portions WHERE command_id = NEW.id;
            IF output_count NOT BETWEEN 1 AND 2 OR original.quantity IS DISTINCT FROM (
                SELECT sum(quantity) FROM lot_portions WHERE command_id = NEW.id
            ) OR EXISTS (SELECT 1 FROM lot_portions WHERE command_id = NEW.id AND
                (lot_id <> original.lot_id OR parent_id IS DISTINCT FROM original.id)) THEN
                RAISE EXCEPTION 'Correction outputs must conserve input quantity and provenance' USING ERRCODE = '23514';
            END IF;
            IF correction.status = 'cancelled' THEN
                IF output_count <> 1 OR EXISTS(SELECT 1 FROM lot_portions WHERE command_id = NEW.id AND chamber_id <> original.chamber_id) THEN
                    RAISE EXCEPTION 'Cancellation restores the input location' USING ERRCODE = '23514';
                END IF;
            ELSE
                IF original.chamber_id = correction.destination_id OR correction.quantity > original.quantity
                    OR correction.quantity IS DISTINCT FROM (SELECT sum(quantity) FROM lot_portions WHERE command_id = NEW.id AND chamber_id = correction.destination_id)
                    OR EXISTS(SELECT 1 FROM lot_portions WHERE command_id = NEW.id AND chamber_id NOT IN (original.chamber_id, correction.destination_id)) THEN
                    RAISE EXCEPTION 'Corrected outputs must match the declared movement' USING ERRCODE = '23514';
                END IF;
            END IF;
            RETURN NEW;
        END;
        $$;

        CREATE OR REPLACE FUNCTION check_lot_revision() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE correction lot_revisions; intake_date DATE;
        BEGIN
            IF NEW.kind <> 'correct_lot' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO correction FROM lot_revisions WHERE command_id = NEW.id;
            IF NOT FOUND THEN RAISE EXCEPTION 'Lot corrections require a complete revision' USING ERRCODE = '23514'; END IF;
            SELECT received_on INTO intake_date FROM effective_lot_intakes WHERE lot_id = correction.lot_id;
            IF correction.created_on IS DISTINCT FROM intake_date OR correction.created_on > NEW.occurred_on
                OR EXISTS(SELECT 1 FROM lot_portions WHERE command_id = NEW.id)
                OR EXISTS(SELECT 1 FROM portion_consumptions WHERE command_id = NEW.id)
                OR EXISTS(SELECT 1 FROM lot_revisions r JOIN production_commands c ON c.id = r.command_id
                    WHERE r.id = correction.previous_id AND c.sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Lot corrections preserve reception, quantities and sealed predecessors' USING ERRCODE = '23514';
            END IF;
            PERFORM validate_lot_route(correction.lot_id);
            RETURN NEW;
        END;
        $$;

        DROP VIEW sensor_reading_window_values;
        ALTER TABLE sensor_reading_windows DROP COLUMN origin, DROP COLUMN reviewed, DROP COLUMN conflicted;
        CREATE VIEW sensor_reading_window_values AS
            SELECT w.*,w.starts_at + interval '5 minutes' AS ends_at,
                w.value_sum / NULLIF(w.numeric_count,0) AS mean,
                w.sample_count - w.numeric_count AS invalid_count,
                CASE s.metric WHEN 'temperature' THEN '°C' ELSE '%' END AS unit, s.source_id,s.metric
            FROM sensor_reading_windows w JOIN sensors s ON s.id=w.sensor_id;
    "#).unprepared().await?;
    Ok(())
}
