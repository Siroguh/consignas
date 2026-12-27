use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE chamber_setpoint_history ADD COLUMN effective_at timestamptz;
         ALTER TABLE chamber_setpoint_history DISABLE TRIGGER setpoint_history_immutable;
         UPDATE chamber_setpoint_history SET effective_at = recorded_at;
         ALTER TABLE chamber_setpoint_history ENABLE TRIGGER setpoint_history_immutable;
         ALTER TABLE chamber_setpoint_history ALTER COLUMN effective_at SET NOT NULL;
         CREATE INDEX setpoint_effective_time ON chamber_setpoint_history(chamber_id,effective_at,revision);

         ALTER TABLE manual_setpoints ADD COLUMN starts_at timestamptz;
         ALTER TABLE manual_setpoints DISABLE TRIGGER manual_setpoints_immutable;
         UPDATE manual_setpoints m SET starts_at = COALESCE((SELECT min(h.effective_at) FROM chamber_setpoint_history h
             WHERE h.command_id=m.command_id AND h.chamber_id=m.chamber_id),c.recorded_at)
             FROM production_commands c WHERE c.id=m.command_id;
         ALTER TABLE manual_setpoints ENABLE TRIGGER manual_setpoints_immutable;
         ALTER TABLE manual_setpoints ALTER COLUMN starts_at SET NOT NULL;
         CREATE INDEX manual_start ON manual_setpoints(chamber_id,starts_at,id);

         ALTER TABLE manual_setpoint_endings ADD COLUMN effective_at timestamptz;
         ALTER TABLE manual_setpoint_endings DISABLE TRIGGER manual_endings_immutable;
         UPDATE manual_setpoint_endings SET effective_at = CASE WHEN effective_on < (recorded_at AT TIME ZONE 'Europe/Madrid')::date
             THEN effective_on::timestamp AT TIME ZONE 'Europe/Madrid' ELSE recorded_at END;
         ALTER TABLE manual_setpoint_endings ENABLE TRIGGER manual_endings_immutable;
         ALTER TABLE manual_setpoint_endings DROP CONSTRAINT manual_setpoint_endings_pkey,
             ADD PRIMARY KEY(manual_id,effective_at);
         CREATE VIEW effective_manual_endings AS SELECT DISTINCT ON (manual_id) * FROM manual_setpoint_endings
             ORDER BY manual_id,effective_at;

         CREATE TABLE setpoint_supersessions (
             history_id bigint PRIMARY KEY REFERENCES chamber_setpoint_history(id),
             command_id bigint NOT NULL REFERENCES production_commands(id)
         );
         CREATE TRIGGER supersessions_guard BEFORE INSERT ON setpoint_supersessions FOR EACH ROW EXECUTE FUNCTION guard_production_child();
         CREATE TRIGGER supersessions_immutable BEFORE DELETE OR UPDATE ON setpoint_supersessions FOR EACH ROW EXECUTE FUNCTION reject_evidence_change();
         CREATE TRIGGER supersessions_no_truncate BEFORE TRUNCATE ON setpoint_supersessions FOR EACH STATEMENT EXECUTE FUNCTION reject_evidence_change();
         CREATE VIEW effective_setpoint_history AS SELECT h.* FROM chamber_setpoint_history h
             WHERE NOT EXISTS (SELECT 1 FROM setpoint_supersessions s WHERE s.history_id=h.id);",
    ).unprepared().await?;
    Ok(())
}
