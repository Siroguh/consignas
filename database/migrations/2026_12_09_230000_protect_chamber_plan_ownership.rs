use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE plans DROP CONSTRAINT plans_code_key;
        CREATE UNIQUE INDEX plans_template_code ON plans(code) WHERE chamber_id IS NULL;

        CREATE OR REPLACE FUNCTION guard_chamber_plan_interval() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE calendar chamber_plan_revisions; owner BIGINT;
        BEGIN
            SELECT * INTO calendar FROM chamber_plan_revisions WHERE id=NEW.revision_id FOR UPDATE;
            IF NOT FOUND OR calendar.sealed_at IS NOT NULL THEN
                RAISE EXCEPTION 'Calendar is sealed' USING ERRCODE='23514';
            END IF;
            SELECT p.chamber_id INTO owner FROM plan_versions v JOIN plans p ON p.id=v.plan_id
                WHERE v.id=NEW.plan_version_id AND v.published_at IS NOT NULL;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'A published version is required' USING ERRCODE='23514';
            END IF;
            NEW.starts_at := COALESCE(NEW.starts_at, NEW.starts_on::timestamp AT TIME ZONE 'Europe/Madrid');
            NEW.ends_at := COALESCE(NEW.ends_at, NEW.ends_on::timestamp AT TIME ZONE 'Europe/Madrid');
            IF owner IS NOT NULL AND owner<>calendar.chamber_id AND NOT EXISTS(
                SELECT 1 FROM chamber_plan_intervals previous WHERE previous.revision_id=calendar.previous_id
                    AND previous.plan_version_id=NEW.plan_version_id AND previous.starts_at=NEW.starts_at
                    AND NEW.ends_at<=calendar.recorded_at
                    AND tstzrange(NEW.starts_at,NEW.ends_at,'[)') <@ tstzrange(previous.starts_at,previous.ends_at,'[)')
            ) THEN
                RAISE EXCEPTION 'A chamber-owned version cannot be shared' USING ERRCODE='23514';
            END IF;
            IF EXISTS(SELECT 1 FROM chamber_plan_intervals WHERE revision_id=NEW.revision_id
                AND tstzrange(starts_at,ends_at,'[)') && tstzrange(NEW.starts_at,NEW.ends_at,'[)')) THEN
                RAISE EXCEPTION 'Overlapping versions' USING ERRCODE='23514';
            END IF;
            RETURN NEW;
        END; $$;

        CREATE FUNCTION guard_plan_edit_scope() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            IF NEW.editing AND NOT OLD.editing AND (
                EXISTS(SELECT 1 FROM plans WHERE id=NEW.plan_id AND archived_at IS NOT NULL)
                OR EXISTS(SELECT 1 FROM plan_versions WHERE plan_id=NEW.plan_id AND revision>NEW.revision)
                OR EXISTS(SELECT 1 FROM chamber_plan_intervals i
                    JOIN chamber_plan_revisions r ON r.id=i.revision_id JOIN plans p ON p.id=NEW.plan_id
                    WHERE i.plan_version_id=NEW.id AND p.chamber_id IS DISTINCT FROM r.chamber_id)
            ) THEN
                RAISE EXCEPTION 'Only the current unshared active plan version can be edited' USING ERRCODE='23514';
            END IF;
            RETURN NEW;
        END; $$;
        CREATE TRIGGER plan_version_edit_scope BEFORE UPDATE ON plan_versions
            FOR EACH ROW EXECUTE FUNCTION guard_plan_edit_scope();
    "#,
    )
    .unprepared()
    .await?;
    Ok(())
}
