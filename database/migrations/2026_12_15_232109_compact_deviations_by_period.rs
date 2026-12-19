use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE plan_deviation_rules ADD COLUMN response jsonb",
        "CREATE TABLE alert_rule_versions (
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, chamber_id bigint NOT NULL REFERENCES chambers(id),
            actor_id bigint NOT NULL REFERENCES actors(id),revision integer NOT NULL CHECK (revision>0), command_id uuid NOT NULL UNIQUE,
            reason text NOT NULL CHECK (btrim(reason)<>''), recorded_at timestamptz NOT NULL,
            effective_at timestamptz NOT NULL, rules jsonb NOT NULL CHECK(jsonb_typeof(rules)='array'),
            UNIQUE(chamber_id, revision))",
        "CREATE TRIGGER alert_rules_immutable BEFORE UPDATE OR DELETE ON alert_rule_versions FOR EACH ROW EXECUTE FUNCTION reject_evidence_change()",
        "CREATE TABLE alerts (
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, incident_id bigint UNIQUE REFERENCES incidents(id),
            chamber_id bigint NOT NULL REFERENCES chambers(id), lot_id bigint REFERENCES lots(id), sensor_id bigint REFERENCES sensors(id),
            severity text NOT NULL DEFAULT 'error' CHECK(severity IN ('warning','error')),
            condition text NOT NULL DEFAULT 'plan_outside',
            scope_key text NOT NULL, policy_version text NOT NULL,
            starts_at timestamptz NOT NULL, threshold_at timestamptz NOT NULL, ends_at timestamptz NOT NULL,
            active boolean NOT NULL, withdrawn boolean NOT NULL DEFAULT false, details jsonb NOT NULL,
            CHECK (num_nonnulls(lot_id,sensor_id)=1),CHECK (starts_at <= threshold_at AND threshold_at <= ends_at))",
        "CREATE INDEX alerts_chamber ON alerts(chamber_id, ends_at) WHERE NOT withdrawn",
        "CREATE INDEX alerts_lot ON alerts(lot_id, id)",
        "CREATE INDEX alerts_sensor ON alerts(sensor_id, id) WHERE sensor_id IS NOT NULL",
        "CREATE TABLE alert_corrections (
            id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY, alert_id bigint NOT NULL REFERENCES alerts(id),
            recorded_at timestamptz NOT NULL, evidence jsonb NOT NULL)",
        "CREATE INDEX alert_corrections_by_alert ON alert_corrections(alert_id,id)",
        "CREATE TRIGGER alert_corrections_immutable BEFORE UPDATE OR DELETE ON alert_corrections FOR EACH ROW EXECUTE FUNCTION reject_evidence_change()",
        "ALTER TABLE incident_revisions ADD COLUMN deviation_evidence jsonb, DROP CONSTRAINT incident_revisions_target_count_check,
            ADD CHECK (target_count>0 OR (target_count=0 AND (deviation_evidence->>'sensor_id') IS NOT NULL))",
        "INSERT INTO incident_categories VALUES ('sensor_condition','Condición de sensor',true)",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"),"/database/migrations/compact_legacy_alerts.sql")),
        "DROP TRIGGER deviation_links_guard ON deviation_incident_links",
        "CREATE TRIGGER deviation_links_guard BEFORE INSERT ON deviation_incident_links FOR EACH ROW WHEN (NEW.run_id IS NOT NULL) EXECUTE FUNCTION guard_deviation_child()",
        "ALTER TABLE deviation_incident_links DROP CONSTRAINT deviation_incident_links_pkey,
            ADD COLUMN id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY",
        "ALTER TABLE deviation_incident_links ALTER COLUMN run_id DROP NOT NULL",
        "ALTER TABLE deviation_work ADD COLUMN input_version bigint NOT NULL DEFAULT 0,
            ADD COLUMN evaluated_through timestamptz, ADD COLUMN pending_from timestamptz",
        "UPDATE deviation_work SET input_version=evaluated_generation+1,leased_until=NULL,lease_token=lease_token+1,available_at='epoch'",
        "INSERT INTO deviation_work(chamber_id,available_at) SELECT DISTINCT p.chamber_id,'epoch'::timestamptz FROM lot_portions p
            JOIN chambers c ON c.id=p.chamber_id WHERE c.kind<>'terminal' ON CONFLICT DO NOTHING",
        "DROP TRIGGER deviations_consumptions ON portion_consumptions",
        "DROP TRIGGER deviations_lots ON lot_revisions",
        "DROP TRIGGER deviations_mapping ON sensor_mapping_revisions",
        "DROP TRIGGER deviations_plans ON chamber_plan_revisions",
        "DROP TRIGGER deviations_portions ON lot_portions",
        "DROP FUNCTION invalidate_deviations()",
        "DROP TABLE deviation_generation",
        "CREATE FUNCTION request_evaluation(target bigint, since timestamptz) RETURNS void LANGUAGE sql AS $$
            INSERT INTO deviation_work(chamber_id,available_at,pending_from)
            SELECT id,'epoch',since FROM chambers WHERE id=target AND kind<>'terminal'
                AND (EXISTS (SELECT 1 FROM lot_portions WHERE chamber_id=target)
                    OR EXISTS (SELECT 1 FROM alert_rule_versions WHERE chamber_id=target))
            ON CONFLICT(chamber_id) DO UPDATE SET input_version=deviation_work.input_version+1,
                pending_from=least(deviation_work.pending_from,excluded.pending_from),available_at='epoch'
        $$",
        "CREATE FUNCTION request_route_evaluations() RETURNS trigger LANGUAGE plpgsql AS $$
        DECLARE lot bigint;
        BEGIN
            IF TG_TABLE_NAME='chamber_plan_revisions' THEN
                PERFORM request_evaluation(NEW.chamber_id,'epoch');
            ELSIF TG_TABLE_NAME='sensor_mapping_revisions' THEN
                PERFORM request_evaluation(target,'epoch') FROM (
                    SELECT DISTINCT i.chamber_id AS target FROM sensor_mapping_revisions r
                    JOIN sensor_mapping_intervals i ON i.revision_id=r.id WHERE r.sensor_id=NEW.sensor_id ORDER BY 1) chambers;
            ELSE
                IF TG_TABLE_NAME='portion_consumptions' THEN
                    SELECT lot_id INTO lot FROM lot_portions WHERE id=NEW.portion_id;
                ELSE lot:=NEW.lot_id;
                END IF;
                PERFORM request_evaluation(target,'epoch') FROM (
                    SELECT DISTINCT chamber_id AS target FROM lot_portions WHERE lot_id=lot ORDER BY 1) chambers;
            END IF;
            RETURN NULL;
        END $$",
        "CREATE TRIGGER deviations_consumptions AFTER INSERT ON portion_consumptions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
        "CREATE TRIGGER deviations_portions AFTER INSERT ON lot_portions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
        "CREATE TRIGGER deviations_lots AFTER INSERT ON lot_revisions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
        "CREATE TRIGGER deviations_history AFTER INSERT ON lot_history_revisions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
        "CREATE TRIGGER deviations_mapping AFTER UPDATE OF sealed_at ON sensor_mapping_revisions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
        "CREATE TRIGGER deviations_plans AFTER UPDATE OF sealed_at ON chamber_plan_revisions FOR EACH ROW EXECUTE FUNCTION request_route_evaluations()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
