use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE incident_deletions (
            incident_id bigint PRIMARY KEY REFERENCES incidents(id),
            command_id bigint UNIQUE NOT NULL REFERENCES production_commands(id))",
        "CREATE TRIGGER incident_deletions_guard BEFORE INSERT ON incident_deletions FOR EACH ROW EXECUTE FUNCTION guard_production_child()",
        "CREATE TRIGGER incident_deletions_immutable BEFORE UPDATE OR DELETE ON incident_deletions FOR EACH ROW EXECUTE FUNCTION reject_evidence_change()",
        "CREATE TRIGGER incident_deletions_no_truncate BEFORE TRUNCATE ON incident_deletions FOR EACH STATEMENT EXECUTE FUNCTION reject_evidence_change()",
        "ALTER TABLE plan_edits ALTER COLUMN version_id DROP NOT NULL,
            ADD COLUMN template_name text CHECK (length(btrim(template_name)) BETWEEN 1 AND 255),
            ADD COLUMN name_revision integer CHECK (name_revision > 0),
            ADD UNIQUE (plan_id, name_revision),
            ADD CHECK ((version_id IS NULL) = (template_name IS NOT NULL) AND (template_name IS NULL) = (name_revision IS NULL))",
        "CREATE VIEW effective_plans AS SELECT p.id,p.code,COALESCE(e.template_name,p.name) AS name,
            p.created_at,p.actor_id,p.reason,p.command_id,p.command_payload,p.archived_at,p.chamber_id,
            COALESCE(e.name_revision,0) AS name_revision FROM plans p
            LEFT JOIN LATERAL (SELECT template_name,name_revision FROM plan_edits WHERE plan_id=p.id
                AND name_revision IS NOT NULL ORDER BY name_revision DESC LIMIT 1) e ON true",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
