-- PostgreSQL 18 · Consignas
BEGIN;
SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET transaction_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;
CREATE FUNCTION public.check_intake_revision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE correction lot_intake_revisions;
        BEGIN
            IF NEW.kind <> 'correct_intake' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO correction FROM lot_intake_revisions WHERE command_id = NEW.id;
            IF NOT FOUND OR correction.received_on > NEW.occurred_on
                OR EXISTS(SELECT 1 FROM lot_intake_revisions r JOIN production_commands c ON c.id = r.command_id
                    WHERE r.id = correction.previous_id AND c.sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Intake corrections require a complete revision and sealed predecessor' USING ERRCODE = '23514';
            END IF;
            PERFORM validate_lot_intake(correction.lot_id);
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.check_lot_revision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE correction lot_revisions; intake_date date; previous_root bigint;
        BEGIN
            IF NEW.kind <> 'correct_lot' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO STRICT correction FROM lot_revisions WHERE command_id=NEW.id;
            SELECT received_on INTO intake_date FROM effective_lot_intakes WHERE lot_id=correction.lot_id;
            IF correction.created_on IS DISTINCT FROM intake_date OR correction.created_on > NEW.occurred_on
                OR EXISTS(SELECT 1 FROM lot_revisions r JOIN production_commands c ON c.id=r.command_id
                    WHERE r.id=correction.previous_id AND c.sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Invalid lot revision' USING ERRCODE='23514';
            END IF;
            IF correction.initial_quantity IS NULL THEN
                IF EXISTS(SELECT 1 FROM lot_portions WHERE command_id=NEW.id)
                    OR EXISTS(SELECT 1 FROM portion_consumptions WHERE command_id=NEW.id) THEN
                    RAISE EXCEPTION 'Only quantity corrections can replace the intake portion' USING ERRCODE='23514';
                END IF;
            ELSE
                SELECT id INTO STRICT previous_root FROM lot_portions WHERE lot_id=correction.lot_id
                    AND parent_id IS NULL AND command_id<>NEW.id ORDER BY id DESC LIMIT 1;
                IF (SELECT count(*) FROM lot_portions WHERE command_id=NEW.id)<>1
                    OR NOT EXISTS(SELECT 1 FROM lot_portions p JOIN lot_intakes i ON i.lot_id=p.lot_id
                        WHERE p.command_id=NEW.id AND p.lot_id=correction.lot_id AND p.chamber_id=i.chamber_id
                        AND p.parent_id IS NULL AND p.quantity=correction.initial_quantity)
                    OR EXISTS(SELECT 1 FROM portion_consumptions WHERE command_id=NEW.id AND portion_id<>previous_root)
                    OR NOT EXISTS(SELECT 1 FROM portion_consumptions WHERE portion_id=previous_root) THEN
                    RAISE EXCEPTION 'Quantity correction requires one replacement intake portion' USING ERRCODE='23514';
                END IF;
            END IF;
            PERFORM validate_lot_route(correction.lot_id);
            RETURN NEW;
        END; $$;
CREATE FUNCTION public.check_movement_correction() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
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
CREATE FUNCTION public.guard_chamber_plan_interval() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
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
CREATE FUNCTION public.guard_chamber_plan_revision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.sealed_at IS NOT NULL OR (NEW.previous_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM chamber_plan_revisions WHERE id = NEW.previous_id AND sealed_at IS NOT NULL
                )) THEN
                    RAISE EXCEPTION 'Build chamber plans from a sealed predecessor before sealing' USING ERRCODE = '23514';
                END IF;
                IF EXISTS (SELECT 1 FROM chambers WHERE id = NEW.chamber_id AND kind = 'terminal') THEN
                    RAISE EXCEPTION 'A terminal destination cannot apply a chamber plan' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' OR OLD.sealed_at IS NOT NULL
                OR (to_jsonb(NEW) - 'sealed_at' - 'previous_revision')
                    IS DISTINCT FROM (to_jsonb(OLD) - 'sealed_at' - 'previous_revision') THEN
                RAISE EXCEPTION 'Chamber plan revisions cannot be rewritten or removed' USING ERRCODE = '23514';
            END IF;
            IF NEW.sealed_at IS NOT NULL AND NEW.interval_count <> (
                SELECT count(*) FROM chamber_plan_intervals WHERE revision_id = NEW.id
            ) THEN
                RAISE EXCEPTION 'A chamber plan revision must contain all declared intervals' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_deviation_work() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF TG_OP = 'DELETE' OR NEW.chamber_id <> OLD.chamber_id OR NEW.lease_token < OLD.lease_token
                OR NEW.attempts < OLD.attempts OR NEW.evaluated_generation < OLD.evaluated_generation THEN
                RAISE EXCEPTION 'Evaluation work identity and fencing are durable' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_incident_child() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            PERFORM 1 FROM incident_revisions WHERE id = NEW.revision_id AND sealed_at IS NULL FOR UPDATE;
            IF NOT FOUND THEN RAISE EXCEPTION 'Cannot extend sealed incident evidence' USING ERRCODE = '23514'; END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_incident_revision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.sealed_at IS NOT NULL OR (NEW.previous_id IS NOT NULL AND NOT EXISTS(
                    SELECT 1 FROM incident_revisions WHERE id = NEW.previous_id AND sealed_at IS NOT NULL)) THEN
                    RAISE EXCEPTION 'Build incident revisions from sealed predecessors' USING ERRCODE = '23514';
                END IF;
            ELSE
                IF TG_OP = 'DELETE' OR OLD.sealed_at IS NOT NULL OR (to_jsonb(NEW)-'sealed_at'-'previous_revision') IS DISTINCT FROM (to_jsonb(OLD)-'sealed_at'-'previous_revision') THEN
                    RAISE EXCEPTION 'Incident revisions are immutable' USING ERRCODE = '23514';
                END IF;
                IF NEW.sealed_at IS NOT NULL AND (NEW.target_count <> (SELECT count(*) FROM incident_lots WHERE revision_id = NEW.id)
                    OR NEW.finding_count <> (SELECT count(*) FROM incident_findings WHERE revision_id = NEW.id)) THEN
                    RAISE EXCEPTION 'Incident evidence must be complete' USING ERRCODE = '23514';
                END IF;
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_plan_child() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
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
CREATE FUNCTION public.guard_plan_version() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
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
CREATE FUNCTION public.guard_production_child() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            PERFORM 1 FROM production_commands WHERE id = NEW.command_id AND receipt IS NULL FOR UPDATE;
            IF NOT FOUND THEN
                RAISE EXCEPTION 'Cannot extend sealed production commands' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_production_command() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE input lot_portions; output_count INTEGER;
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.receipt IS NOT NULL THEN
                    RAISE EXCEPTION 'Seal commands after their effects' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' OR OLD.receipt IS NOT NULL OR
                (to_jsonb(NEW) - 'receipt' - 'sealed_at') IS DISTINCT FROM (to_jsonb(OLD) - 'receipt' - 'sealed_at') THEN
                RAISE EXCEPTION 'Production commands are immutable' USING ERRCODE = '23514';
            END IF;
            IF NEW.receipt IS NOT NULL AND NEW.kind = 'move' THEN
                IF (SELECT count(*) FROM portion_consumptions WHERE command_id = NEW.id) <> 1 THEN
                    RAISE EXCEPTION 'A movement consumes exactly one portion' USING ERRCODE = '23514';
                END IF;
                SELECT p.* INTO input FROM lot_portions p JOIN portion_consumptions c ON c.portion_id = p.id WHERE c.command_id = NEW.id;
                SELECT count(*) INTO output_count FROM lot_portions WHERE command_id = NEW.id;
                IF output_count NOT BETWEEN 1 AND 2 OR input.quantity IS DISTINCT FROM
                    (SELECT sum(quantity) FROM lot_portions WHERE command_id = NEW.id)
                    OR EXISTS (SELECT 1 FROM lot_portions WHERE command_id = NEW.id
                        AND (parent_id IS DISTINCT FROM input.id OR lot_id <> input.lot_id)) THEN
                    RAISE EXCEPTION 'Movement outputs must preserve quantity and lot provenance' USING ERRCODE = '23514';
                END IF;
            END IF;
            IF NEW.receipt IS NOT NULL AND NEW.kind = 'receive' THEN
                IF (SELECT count(*) FROM lots WHERE command_id = NEW.id) <> 1 OR
                    (SELECT count(*) FROM lot_portions WHERE command_id = NEW.id) <> 1 OR NOT EXISTS (
                        SELECT 1 FROM lots l JOIN lot_portions p ON p.lot_id = l.id
                        WHERE l.command_id = NEW.id AND p.command_id = NEW.id AND p.parent_id IS NULL AND p.quantity = l.initial_quantity
                    ) THEN
                    RAISE EXCEPTION 'Reception must establish one lot and its full quantity' USING ERRCODE = '23514';
                END IF;
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_sensor_mapping_interval() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE sealed TIMESTAMPTZ;
        BEGIN
            SELECT sealed_at INTO sealed FROM sensor_mapping_revisions WHERE id = NEW.revision_id FOR UPDATE;
            IF NOT FOUND OR sealed IS NOT NULL THEN
                RAISE EXCEPTION 'Cannot append intervals to a sealed or missing mapping' USING ERRCODE = '23514';
            END IF;
            IF EXISTS (
                SELECT 1 FROM sensor_mapping_intervals WHERE revision_id = NEW.revision_id
                AND tstzrange(starts_at, ends_at, '[)') && tstzrange(NEW.starts_at, NEW.ends_at, '[)')
            ) THEN
                RAISE EXCEPTION 'A sensor cannot occupy overlapping locations in a mapping revision' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_sensor_mapping_revision() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF TG_OP = 'INSERT' THEN
                IF NEW.sealed_at IS NOT NULL OR (NEW.previous_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM sensor_mapping_revisions WHERE id = NEW.previous_id AND sealed_at IS NOT NULL
                )) THEN
                    RAISE EXCEPTION 'Build mappings from a sealed predecessor before sealing' USING ERRCODE = '23514';
                END IF;
                RETURN NEW;
            END IF;
            IF TG_OP = 'DELETE' OR OLD.sealed_at IS NOT NULL
                OR (to_jsonb(NEW) - 'sealed_at' - 'previous_revision')
                    IS DISTINCT FROM (to_jsonb(OLD) - 'sealed_at' - 'previous_revision') THEN
                RAISE EXCEPTION 'Mapping revisions cannot be rewritten or removed' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.guard_setpoint_participant() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE expected INTEGER;
        BEGIN
            SELECT participant_count INTO expected FROM chamber_setpoint_history WHERE id = NEW.history_id FOR UPDATE;
            IF NOT FOUND OR (SELECT count(*) FROM chamber_setpoint_lots WHERE history_id = NEW.history_id) >= expected THEN
                RAISE EXCEPTION 'Cannot extend the participants of a complete setpoint record' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.protect_chamber_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (NEW.id, NEW.code, NEW.kind, NEW.created_at)
                IS DISTINCT FROM (OLD.id, OLD.code, OLD.kind, OLD.created_at) THEN
                RAISE EXCEPTION 'Chamber identity cannot be rewritten' USING ERRCODE = '23514';
            END IF;
            IF OLD.kind = 'terminal' AND NEW IS DISTINCT FROM OLD THEN
                RAISE EXCEPTION 'The terminal destination cannot be changed' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.protect_plan_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (to_jsonb(NEW) - 'archived_at') IS DISTINCT FROM (to_jsonb(OLD) - 'archived_at') THEN
                RAISE EXCEPTION 'Plan identity and creation evidence cannot be rewritten' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.protect_sensor_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (NEW.id, NEW.source_id, NEW.entity_key, NEW.metric, NEW.created_at)
                IS DISTINCT FROM
               (OLD.id, OLD.source_id, OLD.entity_key, OLD.metric, OLD.created_at) THEN
                RAISE EXCEPTION 'Sensor identity cannot be rewritten' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.protect_source_identity() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF (NEW.id, NEW.installation_key, NEW.created_at)
                IS DISTINCT FROM (OLD.id, OLD.installation_key, OLD.created_at) THEN
                RAISE EXCEPTION 'Source identity cannot be rewritten' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END;
        $$;
CREATE FUNCTION public.reject_evidence_change() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            RAISE EXCEPTION 'Evidence in % cannot be changed or removed', TG_TABLE_NAME
                USING ERRCODE = '23514';
        END;
        $$;
CREATE FUNCTION public.request_evaluation(target bigint, since timestamp with time zone) RETURNS void
    LANGUAGE sql
    AS $$
            INSERT INTO deviation_work(chamber_id,available_at,pending_from)
            SELECT id,'epoch',since FROM chambers WHERE id=target AND kind<>'terminal'
                AND (EXISTS (SELECT 1 FROM lot_portions WHERE chamber_id=target)
                    OR EXISTS (SELECT 1 FROM alert_rule_versions WHERE chamber_id=target))
            ON CONFLICT(chamber_id) DO UPDATE SET input_version=deviation_work.input_version+1,
                pending_from=least(deviation_work.pending_from,excluded.pending_from),available_at='epoch'
        $$;
CREATE FUNCTION public.request_route_evaluations() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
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
        END $$;
CREATE FUNCTION public.require_chamber_plan_sealed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS (SELECT 1 FROM chamber_plan_revisions WHERE id = NEW.id AND sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit an unfinished chamber plan' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_incident_revision_sealed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS(SELECT 1 FROM incident_revisions WHERE id = NEW.id AND sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit incomplete incident revisions' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_incident_sealed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF NOT EXISTS(SELECT 1 FROM incident_revisions WHERE incident_id = NEW.id AND sealed_at IS NOT NULL)
                OR EXISTS(SELECT 1 FROM incident_revisions WHERE incident_id = NEW.id AND sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit incomplete incidents' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_intake_revision_command() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF NOT EXISTS(SELECT 1 FROM production_commands WHERE id = NEW.command_id
                AND kind = 'correct_intake' AND sealed_at IS NOT NULL) THEN
                RAISE EXCEPTION 'Intake revisions belong to sealed correction commands' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_lot_revision_command() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF NOT EXISTS(SELECT 1 FROM production_commands WHERE id = NEW.command_id AND kind = 'correct_lot' AND sealed_at IS NOT NULL) THEN
                RAISE EXCEPTION 'Lot revisions belong to sealed correction commands' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_plan_published() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS(SELECT 1 FROM plan_versions WHERE id=NEW.id AND published_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit an unfinished plan change' USING ERRCODE='23514';
            END IF;
            RETURN NULL;
        END; $$;
CREATE FUNCTION public.require_production_sealed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS (SELECT 1 FROM production_commands WHERE id = NEW.id AND sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit incomplete production commands' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_sensor_mapping_sealed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS (SELECT 1 FROM sensor_mapping_revisions WHERE id = NEW.id AND sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Cannot commit an unfinished sensor mapping' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_setpoint_participants() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF NEW.participant_count <> (SELECT count(*) FROM chamber_setpoint_lots WHERE history_id = NEW.id) THEN
                RAISE EXCEPTION 'Setpoint records must contain every declared participant' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_valid_lot_intake() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE lot BIGINT;
        BEGIN
            IF TG_TABLE_NAME = 'movement_revisions' THEN
                SELECT lot_id INTO lot FROM lot_intake_transfers WHERE command_id = NEW.movement_id;
            ELSE
                lot := NEW.lot_id;
            END IF;
            IF lot IS NOT NULL THEN PERFORM validate_lot_intake(lot); END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.require_valid_lot_route() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
        DECLARE lot BIGINT;
        BEGIN
            SELECT lot_id INTO lot FROM lot_portions WHERE command_id = NEW.id LIMIT 1;
            IF lot IS NOT NULL THEN PERFORM validate_lot_route(lot); END IF;
            RETURN NULL;
        END;
        $$;
CREATE FUNCTION public.validate_lot_intake(lot bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
        DECLARE intake effective_lot_intakes; movement effective_movements;
        BEGIN
            SELECT * INTO intake FROM effective_lot_intakes WHERE lot_id=lot;
            IF NOT FOUND THEN RETURN; END IF;
            IF NOT EXISTS(SELECT 1 FROM chambers WHERE id=intake.chamber_id AND code='villarroya-01-01-102')
                OR NOT EXISTS(SELECT 1 FROM chambers WHERE id=intake.destination_id AND kind='chamber')
                OR intake.destination_id=intake.chamber_id
                OR intake.received_on IS DISTINCT FROM (SELECT created_on FROM effective_lots WHERE id=lot) THEN
                RAISE EXCEPTION 'Invalid intake origin or destination' USING ERRCODE='23514';
            END IF;
            SELECT m.* INTO movement FROM lot_intake_transfers t JOIN effective_movements m ON m.movement_id=t.command_id WHERE t.lot_id=lot;
            IF FOUND AND (movement.lot_id<>lot OR NOT EXISTS(SELECT 1 FROM effective_portions p
                    WHERE p.id=movement.input_portion_id AND p.lot_id=lot AND p.chamber_id=intake.chamber_id AND p.parent_id IS NULL)
                OR (movement.status='corrected' AND (movement.occurred_on IS DISTINCT FROM intake.due_on
                    OR movement.destination_id IS DISTINCT FROM intake.destination_id
                    OR movement.quantity IS DISTINCT FROM (SELECT initial_quantity FROM effective_lots WHERE id=lot)))
                OR (movement.status='cancelled' AND movement.occurred_on<>intake.received_on)) THEN
                RAISE EXCEPTION 'Managed transfer must follow the full effective intake' USING ERRCODE='23514';
            END IF;
            PERFORM validate_lot_route(lot);
        END; $$;
CREATE FUNCTION public.validate_lot_route(lot bigint) RETURNS void
    LANGUAGE plpgsql
    AS $$
        BEGIN
            IF EXISTS (SELECT 1 FROM effective_movements m LEFT JOIN effective_portions p ON p.id=m.input_portion_id
                LEFT JOIN chambers c ON c.id=p.chamber_id WHERE m.lot_id=lot AND (p.id IS NULL OR p.lot_id<>lot
                    OR m.occurred_on<p.starts_on OR c.kind='terminal' OR (m.status='corrected' AND (m.destination_id=p.chamber_id OR m.quantity>p.quantity))))
                OR EXISTS(SELECT input_portion_id FROM effective_movements WHERE lot_id=lot GROUP BY input_portion_id HAVING count(*)>1) THEN
                RAISE EXCEPTION 'Effective movements require coherent, unique inputs and chronology' USING ERRCODE='23514';
            END IF;
            IF EXISTS (SELECT 1 FROM effective_movements m JOIN lot_portions p ON p.command_id=m.command_id
                WHERE m.lot_id=lot AND (p.parent_id IS DISTINCT FROM m.input_portion_id OR p.id<=m.input_portion_id OR p.lot_id<>lot)) THEN
                RAISE EXCEPTION 'Effective provenance must remain acyclic and within the lot' USING ERRCODE='23514';
            END IF;
            IF EXISTS(SELECT 1 FROM lot_portions p WHERE p.lot_id=lot AND
                (NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)) IS DISTINCT FROM
                (EXISTS(SELECT 1 FROM effective_portion_stays s WHERE s.id=p.id AND s.ends_on IS NULL)))
                OR (SELECT initial_quantity FROM effective_lots WHERE id=lot) IS DISTINCT FROM
                    (SELECT sum(quantity) FROM effective_portion_stays WHERE lot_id=lot AND ends_on IS NULL) THEN
                RAISE EXCEPTION 'Current leaves must exactly conserve the effective lot route' USING ERRCODE='23514';
            END IF;
        END; $$;
SET default_tablespace = '';
SET default_table_access_method = heap;
CREATE TABLE public.actors (
    id bigint NOT NULL,
    kind text NOT NULL,
    source_id bigint,
    label text NOT NULL,
    created_at timestamp(6) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT actors_check CHECK (((kind = 'integration'::text) = (source_id IS NOT NULL))),
    CONSTRAINT actors_kind_check CHECK ((kind = ANY (ARRAY['person'::text, 'integration'::text, 'system'::text]))),
    CONSTRAINT actors_label_check CHECK ((btrim(label) <> ''::text))
);
ALTER TABLE public.actors ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.actors_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.alert_corrections (
    id bigint NOT NULL,
    alert_id bigint NOT NULL,
    recorded_at timestamp with time zone NOT NULL,
    evidence jsonb NOT NULL
);
ALTER TABLE public.alert_corrections ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.alert_corrections_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.alert_rule_versions (
    id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    actor_id bigint NOT NULL,
    revision integer NOT NULL,
    command_id uuid NOT NULL,
    reason text NOT NULL,
    recorded_at timestamp with time zone NOT NULL,
    effective_at timestamp with time zone NOT NULL,
    rules jsonb NOT NULL,
    CONSTRAINT alert_rule_versions_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT alert_rule_versions_revision_check CHECK ((revision > 0)),
    CONSTRAINT alert_rule_versions_rules_check CHECK ((jsonb_typeof(rules) = 'array'::text))
);
ALTER TABLE public.alert_rule_versions ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.alert_rule_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.alerts (
    id bigint NOT NULL,
    incident_id bigint,
    chamber_id bigint NOT NULL,
    lot_id bigint,
    sensor_id bigint,
    severity text DEFAULT 'error'::text NOT NULL,
    condition text DEFAULT 'plan_outside'::text NOT NULL,
    scope_key text NOT NULL,
    policy_version text NOT NULL,
    starts_at timestamp with time zone NOT NULL,
    threshold_at timestamp with time zone NOT NULL,
    ends_at timestamp with time zone NOT NULL,
    active boolean NOT NULL,
    withdrawn boolean DEFAULT false NOT NULL,
    details jsonb NOT NULL,
    CONSTRAINT alerts_check CHECK ((num_nonnulls(lot_id, sensor_id) = 1)),
    CONSTRAINT alerts_check1 CHECK (((starts_at <= threshold_at) AND (threshold_at <= ends_at))),
    CONSTRAINT alerts_severity_check CHECK ((severity = ANY (ARRAY['warning'::text, 'error'::text])))
);
ALTER TABLE public.alerts ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.alerts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.api_tokens (
    id bigint NOT NULL,
    actor_id bigint NOT NULL,
    name text NOT NULL,
    token_sha256 text NOT NULL,
    can_write_catalogue boolean DEFAULT false NOT NULL,
    created_at timestamp(6) with time zone NOT NULL,
    expires_at timestamp(6) with time zone NOT NULL,
    revoked_at timestamp(6) with time zone,
    can_write_plans boolean DEFAULT false NOT NULL,
    can_write_production boolean DEFAULT false NOT NULL,
    CONSTRAINT api_tokens_check CHECK ((expires_at > created_at)),
    CONSTRAINT api_tokens_name_check CHECK ((btrim(name) <> ''::text)),
    CONSTRAINT api_tokens_token_sha256_check CHECK ((token_sha256 ~ '^[0-9a-f]{64}$'::text))
);
ALTER TABLE public.api_tokens ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.api_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.cache (
    key character varying(255) NOT NULL,
    value text NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.cache_locks (
    key character varying(255) NOT NULL,
    owner character varying(255) NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.capture_events (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    source_epoch_id bigint NOT NULL,
    sensor_id bigint,
    event_key text NOT NULL,
    kind text NOT NULL,
    reported_at timestamp(6) with time zone,
    received_at timestamp(6) with time zone NOT NULL,
    details jsonb NOT NULL,
    payload_sha256 bytea NOT NULL,
    CONSTRAINT capture_events_details_check CHECK ((jsonb_typeof(details) = 'object'::text)),
    CONSTRAINT capture_events_event_key_check CHECK ((btrim(event_key) <> ''::text)),
    CONSTRAINT capture_events_kind_check CHECK ((kind = ANY (ARRAY['heartbeat'::text, 'capture_paused'::text, 'capture_resumed'::text, 'storage_error'::text, 'history_limitation'::text, 'source_restart'::text])))
);
ALTER TABLE public.capture_events ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.capture_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.chamber_changes (
    id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    revision integer NOT NULL,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    operation text NOT NULL,
    before_state jsonb,
    after_state jsonb NOT NULL,
    CONSTRAINT chamber_changes_after_state_check CHECK ((jsonb_typeof(after_state) = 'object'::text)),
    CONSTRAINT chamber_changes_before_state_check CHECK ((jsonb_typeof(before_state) = 'object'::text)),
    CONSTRAINT chamber_changes_check CHECK (((operation = 'created'::text) = (before_state IS NULL))),
    CONSTRAINT chamber_changes_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT chamber_changes_operation_check CHECK ((operation = ANY (ARRAY['created'::text, 'renamed'::text, 'archived'::text, 'restored'::text]))),
    CONSTRAINT chamber_changes_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT chamber_changes_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.chamber_changes ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.chamber_changes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.chamber_controls (
    chamber_id bigint NOT NULL,
    revision bigint DEFAULT 0 NOT NULL,
    reference_lot_id bigint,
    active_manual_id bigint,
    last_operation_on date,
    snapshot jsonb
);
CREATE TABLE public.chamber_plan_intervals (
    id bigint NOT NULL,
    revision_id bigint NOT NULL,
    plan_version_id bigint NOT NULL,
    starts_on date NOT NULL,
    ends_on date,
    starts_at timestamp(6) with time zone NOT NULL,
    ends_at timestamp(6) with time zone,
    CONSTRAINT chamber_plan_intervals_check CHECK (((ends_on IS NULL) OR (ends_on >= starts_on))),
    CONSTRAINT chamber_plan_intervals_check1 CHECK (((ends_at IS NULL) OR (ends_at > starts_at))),
    CONSTRAINT chamber_plan_intervals_starts_on_check CHECK (((starts_on >= '0001-01-01'::date) AND (starts_on <= '9999-12-31'::date)))
);
ALTER TABLE public.chamber_plan_intervals ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.chamber_plan_intervals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.chamber_plan_revisions (
    id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    calendar_policy text NOT NULL,
    timezone text NOT NULL,
    origin_day integer NOT NULL,
    interval_count integer NOT NULL,
    sealed_at timestamp(6) with time zone,
    CONSTRAINT chamber_plan_revisions_calendar_policy_check CHECK ((calendar_policy = 'production-days-v1'::text)),
    CONSTRAINT chamber_plan_revisions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT chamber_plan_revisions_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT chamber_plan_revisions_interval_count_check CHECK (((interval_count >= 0) AND (interval_count <= 1000))),
    CONSTRAINT chamber_plan_revisions_origin_day_check CHECK ((origin_day = 1)),
    CONSTRAINT chamber_plan_revisions_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT chamber_plan_revisions_revision_check CHECK ((revision > 0)),
    CONSTRAINT chamber_plan_revisions_timezone_check CHECK ((timezone = 'Europe/Madrid'::text))
);
ALTER TABLE public.chamber_plan_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.chamber_plan_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.chamber_setpoint_history (
    id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    revision bigint NOT NULL,
    effective_on date NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    actor_id bigint NOT NULL,
    cause text NOT NULL,
    command_id bigint,
    snapshot jsonb NOT NULL,
    participant_count integer DEFAULT 0 NOT NULL,
    CONSTRAINT chamber_setpoint_history_participant_count_check CHECK ((participant_count >= 0))
);
ALTER TABLE public.chamber_setpoint_history ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.chamber_setpoint_history_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.chamber_setpoint_lots (
    history_id bigint NOT NULL,
    lot_id bigint NOT NULL,
    quantity numeric NOT NULL,
    lot_revision_id bigint,
    CONSTRAINT chamber_setpoint_lots_quantity_check CHECK ((quantity > (0)::numeric))
);
CREATE TABLE public.chambers (
    id bigint NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    created_at timestamp(6) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    archived_at timestamp(6) with time zone,
    kind text DEFAULT 'chamber'::text NOT NULL,
    catalogue_revision integer DEFAULT 0 NOT NULL,
    CONSTRAINT chambers_catalogue_revision_check CHECK ((catalogue_revision >= 0)),
    CONSTRAINT chambers_code_check CHECK ((btrim(code) <> ''::text)),
    CONSTRAINT chambers_kind_check CHECK ((kind = ANY (ARRAY['chamber'::text, 'storage'::text, 'terminal'::text]))),
    CONSTRAINT chambers_name_check CHECK ((btrim(name) <> ''::text))
);
ALTER TABLE public.chambers ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.chambers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.deviation_incident_links (
    previous_incident_id bigint NOT NULL,
    next_incident_id bigint NOT NULL,
    relation text NOT NULL,
    id bigint NOT NULL,
    CONSTRAINT deviation_incident_links_check CHECK ((previous_incident_id <> next_incident_id)),
    CONSTRAINT deviation_incident_links_relation_check CHECK ((relation = ANY (ARRAY['split'::text, 'merged'::text, 'recomputed'::text])))
);
ALTER TABLE public.deviation_incident_links ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.deviation_incident_links_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.deviation_work (
    chamber_id bigint NOT NULL,
    evaluated_generation bigint DEFAULT '-1'::integer NOT NULL,
    available_at timestamp(6) with time zone NOT NULL,
    next_due_at timestamp(6) with time zone,
    last_evaluated_at timestamp(6) with time zone,
    lease_token bigint DEFAULT 0 NOT NULL,
    leased_until timestamp(6) with time zone,
    attempts bigint DEFAULT 0 NOT NULL,
    last_error text,
    input_version bigint DEFAULT 0 NOT NULL,
    evaluated_through timestamp with time zone,
    pending_from timestamp with time zone
);
CREATE TABLE public.lot_intake_revisions (
    id bigint NOT NULL,
    lot_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    received_on date NOT NULL,
    destination_id bigint NOT NULL,
    due_on date GENERATED ALWAYS AS ((received_on + 15)) STORED,
    command_id bigint NOT NULL,
    CONSTRAINT lot_intake_revisions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT lot_intake_revisions_received_on_check CHECK ((received_on >= '0001-01-01'::date)),
    CONSTRAINT lot_intake_revisions_revision_check CHECK ((revision > 0))
);
CREATE TABLE public.lot_intakes (
    lot_id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    received_on date NOT NULL,
    destination_id bigint NOT NULL,
    due_on date GENERATED ALWAYS AS ((received_on + 15)) STORED,
    command_id bigint NOT NULL,
    CONSTRAINT lot_intakes_check CHECK ((chamber_id <> destination_id)),
    CONSTRAINT lot_intakes_received_on_check CHECK ((received_on >= '0001-01-01'::date))
);
CREATE VIEW public.effective_lot_intakes AS
 SELECT i.lot_id,
    i.chamber_id,
    COALESCE(r.received_on, i.received_on) AS received_on,
    COALESCE(r.destination_id, i.destination_id) AS destination_id,
    COALESCE(r.due_on, i.due_on) AS due_on,
    i.command_id,
    r.id AS revision_id,
    COALESCE(r.revision, 0) AS revision,
    COALESCE(r.command_id, i.command_id) AS latest_command_id
   FROM (public.lot_intakes i
     LEFT JOIN LATERAL ( SELECT lot_intake_revisions.id,
            lot_intake_revisions.lot_id,
            lot_intake_revisions.revision,
            lot_intake_revisions.previous_id,
            lot_intake_revisions.previous_revision,
            lot_intake_revisions.received_on,
            lot_intake_revisions.destination_id,
            lot_intake_revisions.due_on,
            lot_intake_revisions.command_id
           FROM public.lot_intake_revisions
          WHERE (lot_intake_revisions.lot_id = i.lot_id)
          ORDER BY lot_intake_revisions.revision DESC
         LIMIT 1) r ON (true));
CREATE TABLE public.lot_revisions (
    id bigint NOT NULL,
    lot_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    command_id bigint NOT NULL,
    code text NOT NULL,
    created_on date NOT NULL,
    initial_quantity numeric,
    CONSTRAINT lot_revisions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT lot_revisions_code_check CHECK (((btrim(code) <> ''::text) AND (length(code) <= 255))),
    CONSTRAINT lot_revisions_created_on_check CHECK (((created_on >= '0001-01-01'::date) AND (created_on <= '9999-12-31'::date))),
    CONSTRAINT lot_revisions_initial_quantity_check CHECK (((initial_quantity > (0)::numeric) AND (initial_quantity < 'Infinity'::numeric) AND (initial_quantity = trunc(initial_quantity)))),
    CONSTRAINT lot_revisions_revision_check CHECK ((revision > 0))
);
CREATE TABLE public.lots (
    id bigint NOT NULL,
    code text NOT NULL,
    created_on date NOT NULL,
    unit text NOT NULL,
    initial_quantity numeric NOT NULL,
    command_id bigint NOT NULL,
    CONSTRAINT lots_code_check CHECK ((btrim(code) <> ''::text)),
    CONSTRAINT lots_created_on_check CHECK ((created_on >= '0001-01-01'::date)),
    CONSTRAINT lots_initial_quantity_check CHECK (((initial_quantity > (0)::numeric) AND (initial_quantity <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric])))),
    CONSTRAINT lots_piece_unit CHECK ((unit = 'pieces'::text)),
    CONSTRAINT lots_unit_check CHECK ((btrim(unit) <> ''::text)),
    CONSTRAINT lots_whole_pieces CHECK ((initial_quantity = trunc(initial_quantity)))
);
CREATE VIEW public.effective_lots AS
 SELECT l.id,
    COALESCE(r.code, l.code) AS code,
    COALESCE(r.created_on, l.created_on) AS created_on,
    l.unit,
    COALESCE(q.initial_quantity, l.initial_quantity) AS initial_quantity,
    l.command_id,
    r.id AS revision_id,
    COALESCE(r.revision, 0) AS revision,
    COALESCE(q.command_id, l.command_id) AS root_command_id
   FROM ((public.lots l
     LEFT JOIN LATERAL ( SELECT lot_revisions.id,
            lot_revisions.lot_id,
            lot_revisions.revision,
            lot_revisions.previous_id,
            lot_revisions.previous_revision,
            lot_revisions.command_id,
            lot_revisions.code,
            lot_revisions.created_on,
            lot_revisions.initial_quantity
           FROM public.lot_revisions
          WHERE (lot_revisions.lot_id = l.id)
          ORDER BY lot_revisions.revision DESC
         LIMIT 1) r ON (true))
     LEFT JOIN LATERAL ( SELECT lot_revisions.initial_quantity,
            lot_revisions.command_id
           FROM public.lot_revisions
          WHERE ((lot_revisions.lot_id = l.id) AND (lot_revisions.initial_quantity IS NOT NULL))
          ORDER BY lot_revisions.revision DESC
         LIMIT 1) q ON (true));
CREATE TABLE public.lot_portions (
    id bigint NOT NULL,
    lot_id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    quantity numeric NOT NULL,
    parent_id bigint,
    command_id bigint NOT NULL,
    CONSTRAINT lot_portions_quantity_check CHECK (((quantity > (0)::numeric) AND (quantity <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric])))),
    CONSTRAINT portions_whole_pieces CHECK ((quantity = trunc(quantity)))
);
CREATE TABLE public.movement_revisions (
    id bigint NOT NULL,
    movement_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    command_id bigint NOT NULL,
    status text NOT NULL,
    destination_id bigint,
    quantity numeric,
    occurred_on date NOT NULL,
    input_portion_id bigint NOT NULL,
    root_command_id bigint NOT NULL,
    CONSTRAINT movement_revisions_check CHECK ((((status = 'cancelled'::text) AND (quantity IS NULL) AND (destination_id IS NULL)) OR ((status = 'corrected'::text) AND (quantity IS NOT NULL) AND (destination_id IS NOT NULL)))),
    CONSTRAINT movement_revisions_check1 CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT movement_revisions_quantity_check CHECK (((quantity > (0)::numeric) AND (quantity <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric])))),
    CONSTRAINT movement_revisions_revision_check CHECK ((revision > 0)),
    CONSTRAINT movement_revisions_status_check CHECK ((status = ANY (ARRAY['corrected'::text, 'cancelled'::text]))),
    CONSTRAINT movements_whole_pieces CHECK ((quantity = trunc(quantity)))
);
CREATE TABLE public.portion_consumptions (
    portion_id bigint NOT NULL,
    command_id bigint NOT NULL
);
CREATE TABLE public.production_commands (
    id bigint NOT NULL,
    command_id uuid NOT NULL,
    actor_id bigint NOT NULL,
    kind text NOT NULL,
    payload jsonb NOT NULL,
    reason text NOT NULL,
    occurred_on date NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    receipt jsonb,
    sealed_at timestamp(6) with time zone,
    CONSTRAINT production_commands_check CHECK (((receipt IS NULL) = (sealed_at IS NULL))),
    CONSTRAINT production_commands_kind_check CHECK ((kind = ANY (ARRAY['receive'::text, 'move'::text, 'manual'::text, 'withdraw'::text, 'correct_movement'::text, 'incident'::text, 'incident_action'::text, 'correct_lot'::text, 'correct_intake'::text, 'register_history'::text, 'history_knowledge'::text]))),
    CONSTRAINT production_commands_payload_check CHECK ((jsonb_typeof(payload) = 'object'::text)),
    CONSTRAINT production_commands_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT production_commands_receipt_check CHECK ((jsonb_typeof(receipt) = 'object'::text))
);
CREATE VIEW public.effective_movements AS
 SELECT m.id AS movement_id,
    p.lot_id,
    COALESCE(r.input_portion_id, p.id) AS input_portion_id,
    COALESCE(r.command_id, m.id) AS command_id,
    r.id AS revision_id,
    COALESCE(r.revision, 0) AS revision,
    COALESCE(r.status, 'corrected'::text) AS status,
        CASE
            WHEN (r.id IS NULL) THEN (((m.payload -> 'input'::text) ->> 'destination_id'::text))::bigint
            ELSE r.destination_id
        END AS destination_id,
        CASE
            WHEN (r.id IS NULL) THEN (((m.payload -> 'input'::text) ->> 'quantity'::text))::numeric
            ELSE r.quantity
        END AS quantity,
    COALESCE(r.occurred_on, m.occurred_on) AS occurred_on
   FROM (((public.production_commands m
     JOIN public.portion_consumptions x ON ((x.command_id = m.id)))
     JOIN public.lot_portions p ON ((p.id = x.portion_id)))
     LEFT JOIN LATERAL ( SELECT movement_revisions.id,
            movement_revisions.movement_id,
            movement_revisions.revision,
            movement_revisions.previous_id,
            movement_revisions.previous_revision,
            movement_revisions.command_id,
            movement_revisions.status,
            movement_revisions.destination_id,
            movement_revisions.quantity,
            movement_revisions.occurred_on,
            movement_revisions.input_portion_id,
            movement_revisions.root_command_id
           FROM public.movement_revisions
          WHERE (movement_revisions.movement_id = m.id)
          ORDER BY movement_revisions.revision DESC
         LIMIT 1) r ON (true))
  WHERE (m.kind = 'move'::text);
CREATE TABLE public.plan_edits (
    id bigint NOT NULL,
    plan_id bigint NOT NULL,
    version_id bigint,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    before_content jsonb NOT NULL,
    receipt jsonb NOT NULL,
    template_name text,
    name_revision integer,
    CONSTRAINT plan_edits_check CHECK ((((version_id IS NULL) = (template_name IS NOT NULL)) AND ((template_name IS NULL) = (name_revision IS NULL)))),
    CONSTRAINT plan_edits_name_revision_check CHECK ((name_revision > 0)),
    CONSTRAINT plan_edits_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT plan_edits_template_name_check CHECK (((length(btrim(template_name)) >= 1) AND (length(btrim(template_name)) <= 255)))
);
CREATE TABLE public.plans (
    id bigint NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    created_at timestamp(6) with time zone NOT NULL,
    actor_id bigint NOT NULL,
    reason text NOT NULL,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    archived_at timestamp(6) with time zone,
    chamber_id bigint,
    CONSTRAINT plans_code_check CHECK ((btrim(code) <> ''::text)),
    CONSTRAINT plans_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT plans_name_check CHECK ((btrim(name) <> ''::text)),
    CONSTRAINT plans_reason_check CHECK ((btrim(reason) <> ''::text))
);
CREATE VIEW public.effective_plans AS
 SELECT p.id,
    p.code,
    COALESCE(e.template_name, p.name) AS name,
    p.created_at,
    p.actor_id,
    p.reason,
    p.command_id,
    p.command_payload,
    p.archived_at,
    p.chamber_id,
    COALESCE(e.name_revision, 0) AS name_revision
   FROM (public.plans p
     LEFT JOIN LATERAL ( SELECT plan_edits.template_name,
            plan_edits.name_revision
           FROM public.plan_edits
          WHERE ((plan_edits.plan_id = p.id) AND (plan_edits.name_revision IS NOT NULL))
          ORDER BY plan_edits.name_revision DESC
         LIMIT 1) e ON (true));
CREATE VIEW public.effective_portions AS
 SELECT p.id,
    p.lot_id,
    p.chamber_id,
    p.quantity,
    p.parent_id,
    p.command_id,
        CASE
            WHEN (p.parent_id IS NULL) THEN COALESCE(i.received_on, original.occurred_on)
            ELSE c.occurred_on
        END AS starts_on,
    m.revision_id AS origin_revision_id
   FROM (((((public.lot_portions p
     JOIN public.production_commands c ON ((c.id = p.command_id)))
     JOIN public.effective_lots l ON ((l.id = p.lot_id)))
     JOIN public.production_commands original ON ((original.id = l.command_id)))
     LEFT JOIN public.effective_movements m ON ((m.command_id = p.command_id)))
     LEFT JOIN public.effective_lot_intakes i ON ((i.lot_id = p.lot_id)))
  WHERE ((p.command_id = l.root_command_id) OR (m.movement_id IS NOT NULL));
CREATE VIEW public.effective_portion_stays AS
 SELECT p.id,
    p.lot_id,
    p.chamber_id,
    p.quantity,
    p.parent_id,
    p.command_id,
    p.starts_on,
    p.origin_revision_id,
    m.occurred_on AS ends_on,
    m.command_id AS consumed_by,
    m.revision_id AS ending_revision_id
   FROM (public.effective_portions p
     LEFT JOIN public.effective_movements m ON ((m.input_portion_id = p.id)));
CREATE TABLE public.failed_jobs (
    id bigint NOT NULL,
    job_id character varying(36) NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    error text NOT NULL,
    failed_at timestamp(6) without time zone NOT NULL
);
CREATE SEQUENCE public.failed_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.failed_jobs_id_seq OWNED BY public.failed_jobs.id;
CREATE TABLE public.incident_action_revisions (
    id bigint NOT NULL,
    incident_id bigint NOT NULL,
    action_id uuid NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    description text NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    command_id bigint NOT NULL,
    CONSTRAINT incident_action_revisions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT incident_action_revisions_description_check CHECK (((btrim(description) <> ''::text) AND (length(description) <= 10000))),
    CONSTRAINT incident_action_revisions_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.incident_action_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.incident_action_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.incident_categories (
    code text NOT NULL,
    name text NOT NULL,
    automatic boolean NOT NULL
);
CREATE TABLE public.incident_deletions (
    incident_id bigint NOT NULL,
    command_id bigint NOT NULL
);
CREATE TABLE public.incident_findings (
    revision_id bigint NOT NULL,
    lot_id bigint NOT NULL,
    portion_id bigint NOT NULL,
    plan_version_id bigint NOT NULL,
    step_id bigint NOT NULL,
    setpoint_history_id bigint NOT NULL,
    expected_limits jsonb NOT NULL,
    applied_limits jsonb NOT NULL,
    CONSTRAINT incident_findings_applied_limits_check CHECK ((jsonb_typeof(applied_limits) = 'object'::text)),
    CONSTRAINT incident_findings_expected_limits_check CHECK ((jsonb_typeof(expected_limits) = 'object'::text))
);
CREATE TABLE public.incident_lots (
    revision_id bigint NOT NULL,
    lot_id bigint NOT NULL
);
CREATE TABLE public.incident_revisions (
    id bigint NOT NULL,
    incident_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    title text NOT NULL,
    description text NOT NULL,
    occurred_on date NOT NULL,
    status text NOT NULL,
    fact_status text NOT NULL,
    ended_on date,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    command_id bigint,
    setpoint_history_id bigint,
    target_count integer NOT NULL,
    finding_count integer NOT NULL,
    sealed_at timestamp(6) with time zone,
    deviation_evidence jsonb,
    CONSTRAINT incident_revisions_check CHECK ((ended_on >= occurred_on)),
    CONSTRAINT incident_revisions_check1 CHECK (((fact_status = 'ended'::text) = (ended_on IS NOT NULL))),
    CONSTRAINT incident_revisions_check2 CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT incident_revisions_check3 CHECK (((target_count > 0) OR ((target_count = 0) AND ((deviation_evidence ->> 'sensor_id'::text) IS NOT NULL)))),
    CONSTRAINT incident_revisions_description_check CHECK (((btrim(description) <> ''::text) AND (length(description) <= 10000))),
    CONSTRAINT incident_revisions_fact_status_check CHECK ((fact_status = ANY (ARRAY['recorded'::text, 'active'::text, 'ended'::text, 'unknown'::text, 'superseded'::text]))),
    CONSTRAINT incident_revisions_finding_count_check CHECK ((finding_count >= 0)),
    CONSTRAINT incident_revisions_revision_check CHECK ((revision > 0)),
    CONSTRAINT incident_revisions_status_check CHECK ((status = ANY (ARRAY['open'::text, 'following'::text, 'closed'::text]))),
    CONSTRAINT incident_revisions_title_check CHECK (((btrim(title) <> ''::text) AND (length(title) <= 255)))
);
ALTER TABLE public.incident_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.incident_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.incidents (
    id bigint NOT NULL,
    category text NOT NULL,
    origin text NOT NULL,
    automatic boolean GENERATED ALWAYS AS ((origin = 'automatic'::text)) STORED,
    chamber_id bigint,
    manual_id bigint,
    detection_key text,
    scope_key text,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    CONSTRAINT incidents_check CHECK (((category = 'manual_setpoint'::text) = (manual_id IS NOT NULL))),
    CONSTRAINT incidents_check1 CHECK ((((origin = 'manual'::text) AND (detection_key IS NULL) AND (scope_key IS NULL) AND (manual_id IS NULL)) OR ((origin = 'automatic'::text) AND (detection_key IS NOT NULL) AND (scope_key IS NOT NULL) AND (chamber_id IS NOT NULL)))),
    CONSTRAINT incidents_origin_check CHECK ((origin = ANY (ARRAY['manual'::text, 'automatic'::text])))
);
ALTER TABLE public.incidents ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.incidents_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.job_batch_jobs (
    batch_id character varying(36) NOT NULL,
    job_id character varying(36) NOT NULL,
    status character varying(16) NOT NULL
);
CREATE TABLE public.job_batches (
    id character varying(36) NOT NULL,
    name character varying(255),
    total_jobs integer NOT NULL,
    pending_jobs integer NOT NULL,
    failed_jobs integer NOT NULL,
    options text NOT NULL,
    created_at timestamp(6) without time zone NOT NULL,
    cancelled_at timestamp(6) without time zone,
    finished_at timestamp(6) without time zone
);
CREATE TABLE public.jobs (
    id bigint NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    reserved_at timestamp(6) without time zone,
    available_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone NOT NULL
);
CREATE SEQUENCE public.jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.jobs_id_seq OWNED BY public.jobs.id;
CREATE TABLE public.lot_history_revisions (
    id bigint NOT NULL,
    lot_id bigint NOT NULL,
    revision integer NOT NULL,
    gaps jsonb NOT NULL,
    command_id bigint NOT NULL,
    CONSTRAINT lot_history_revisions_gaps_check CHECK ((jsonb_typeof(gaps) = 'array'::text)),
    CONSTRAINT lot_history_revisions_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.lot_history_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_history_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.lot_intake_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_intake_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.lot_intake_transfers (
    lot_id bigint NOT NULL,
    command_id bigint NOT NULL
);
ALTER TABLE public.lot_portions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_portions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.lot_registration_publications (
    registration_id bigint NOT NULL,
    revision_id bigint NOT NULL,
    lot_id bigint NOT NULL,
    command_id bigint NOT NULL
);
CREATE TABLE public.lot_registration_revisions (
    id bigint NOT NULL,
    registration_id bigint NOT NULL,
    revision integer NOT NULL,
    command_id uuid NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    content jsonb NOT NULL,
    CONSTRAINT lot_registration_revisions_content_check CHECK ((jsonb_typeof(content) = 'object'::text)),
    CONSTRAINT lot_registration_revisions_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT lot_registration_revisions_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.lot_registration_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_registration_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.lot_registrations (
    id bigint NOT NULL,
    created_at timestamp(6) with time zone NOT NULL,
    actor_id bigint NOT NULL
);
ALTER TABLE public.lot_registrations ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_registrations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.lot_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lot_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.lots ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.lots_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.manual_setpoint_endings (
    manual_id bigint NOT NULL,
    effective_on date NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    actor_id bigint NOT NULL,
    cause text NOT NULL,
    command_id bigint,
    CONSTRAINT manual_setpoint_endings_cause_check CHECK ((cause = ANY (ARRAY['plan_changed'::text, 'stage_changed'::text, 'reference_departed'::text, 'reference_replaced'::text, 'empty'::text, 'replaced'::text, 'withdrawn'::text])))
);
CREATE TABLE public.manual_setpoints (
    id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    reference_lot_id bigint NOT NULL,
    plan_revision_id bigint NOT NULL,
    plan_version_id bigint NOT NULL,
    step_id bigint NOT NULL,
    starts_on date NOT NULL,
    next_stage_on date,
    nominal jsonb NOT NULL,
    limits jsonb NOT NULL,
    command_id bigint NOT NULL,
    CONSTRAINT manual_setpoints_check CHECK ((next_stage_on > starts_on)),
    CONSTRAINT manual_setpoints_check1 CHECK (((jsonb_typeof(nominal) = 'object'::text) AND (jsonb_typeof(limits) = 'object'::text))),
    CONSTRAINT manual_setpoints_limits_check CHECK ((limits ?& ARRAY['temperature_min'::text, 'temperature_max'::text, 'humidity_min'::text, 'humidity_max'::text])),
    CONSTRAINT manual_setpoints_limits_check1 CHECK (((jsonb_typeof((limits -> 'temperature_min'::text)) = 'string'::text) AND (jsonb_typeof((limits -> 'temperature_max'::text)) = 'string'::text) AND (jsonb_typeof((limits -> 'humidity_min'::text)) = 'string'::text) AND (jsonb_typeof((limits -> 'humidity_max'::text)) = 'string'::text))),
    CONSTRAINT manual_setpoints_limits_check2 CHECK ((((limits ->> 'temperature_min'::text))::numeric <= ((limits ->> 'temperature_max'::text))::numeric)),
    CONSTRAINT manual_setpoints_limits_check3 CHECK (((((limits ->> 'humidity_min'::text))::numeric >= (0)::numeric) AND (((limits ->> 'humidity_min'::text))::numeric <= (100)::numeric))),
    CONSTRAINT manual_setpoints_limits_check4 CHECK (((((limits ->> 'humidity_max'::text))::numeric >= ((limits ->> 'humidity_min'::text))::numeric) AND (((limits ->> 'humidity_max'::text))::numeric <= (100)::numeric))),
    CONSTRAINT manual_setpoints_limits_check5 CHECK ((((limits ->> 'temperature_min'::text))::numeric <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric]))),
    CONSTRAINT manual_setpoints_limits_check6 CHECK ((((limits ->> 'temperature_max'::text))::numeric <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric])))
);
ALTER TABLE public.manual_setpoints ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.manual_setpoints_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.migrations (
    id integer NOT NULL,
    migration character varying(255) NOT NULL,
    batch integer NOT NULL
);
CREATE SEQUENCE public.migrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.migrations_id_seq OWNED BY public.migrations.id;
ALTER TABLE public.movement_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.movement_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.plan_deviation_rules (
    id bigint NOT NULL,
    version_id bigint NOT NULL,
    step_id bigint NOT NULL,
    "position" integer NOT NULL,
    metric text NOT NULL,
    mode text NOT NULL,
    permitted_below numeric NOT NULL,
    permitted_above numeric NOT NULL,
    duration_hours numeric NOT NULL,
    window_hours numeric,
    response jsonb NOT NULL,
    CONSTRAINT plan_deviation_rules_check CHECK ((((mode = 'continuous'::text) AND (window_hours IS NULL)) OR ((mode = 'cumulative'::text) AND (window_hours IS NOT NULL) AND (window_hours >= duration_hours)))),
    CONSTRAINT plan_deviation_rules_duration_hours_check CHECK ((duration_hours > (0)::numeric)),
    CONSTRAINT plan_deviation_rules_duration_hours_check1 CHECK ((duration_hours <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric]))),
    CONSTRAINT plan_deviation_rules_metric_check CHECK ((metric = ANY (ARRAY['temperature'::text, 'humidity'::text]))),
    CONSTRAINT plan_deviation_rules_mode_check CHECK ((mode = ANY (ARRAY['continuous'::text, 'cumulative'::text]))),
    CONSTRAINT plan_deviation_rules_permitted_above_check CHECK ((permitted_above >= (0)::numeric)),
    CONSTRAINT plan_deviation_rules_permitted_above_check1 CHECK ((permitted_above <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric]))),
    CONSTRAINT plan_deviation_rules_permitted_below_check CHECK ((permitted_below >= (0)::numeric)),
    CONSTRAINT plan_deviation_rules_permitted_below_check1 CHECK ((permitted_below <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric]))),
    CONSTRAINT plan_deviation_rules_position_check CHECK (("position" > 0)),
    CONSTRAINT plan_deviation_rules_window_hours_check CHECK ((window_hours <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric]))),
    CONSTRAINT plan_rule_response CHECK (((jsonb_typeof(response) = 'object'::text) AND (response ?& ARRAY['severity'::text, 'open_incident'::text, 'recovery_minutes'::text]) AND ((response ->> 'severity'::text) = ANY (ARRAY['warning'::text, 'error'::text])) AND (jsonb_typeof((response -> 'severity'::text)) = 'string'::text) AND (jsonb_typeof((response -> 'open_incident'::text)) = 'boolean'::text) AND (jsonb_typeof((response -> 'recovery_minutes'::text)) = 'number'::text) AND ((((response ->> 'recovery_minutes'::text))::numeric >= (0)::numeric) AND (((response ->> 'recovery_minutes'::text))::numeric <= (525600)::numeric)) AND (((response ->> 'recovery_minutes'::text))::numeric = trunc(((response ->> 'recovery_minutes'::text))::numeric))))
);
ALTER TABLE public.plan_deviation_rules ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.plan_deviation_rules_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.plan_edits ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.plan_edits_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.plan_steps (
    id bigint NOT NULL,
    version_id bigint NOT NULL,
    "position" integer NOT NULL,
    name text NOT NULL,
    duration_days integer,
    end_condition text GENERATED ALWAYS AS (
CASE
    WHEN (duration_days IS NULL) THEN 'lot_finished'::text
    ELSE 'duration_elapsed'::text
END) STORED,
    temperature_min numeric NOT NULL,
    temperature_max numeric NOT NULL,
    humidity_min numeric NOT NULL,
    humidity_max numeric NOT NULL,
    rule_count integer NOT NULL,
    CONSTRAINT plan_steps_check CHECK ((temperature_max >= temperature_min)),
    CONSTRAINT plan_steps_check1 CHECK (((humidity_max >= humidity_min) AND (humidity_max <= (100)::numeric))),
    CONSTRAINT plan_steps_duration_days_check CHECK ((duration_days > 0)),
    CONSTRAINT plan_steps_humidity_min_check CHECK (((humidity_min >= (0)::numeric) AND (humidity_min <= (100)::numeric))),
    CONSTRAINT plan_steps_name_check CHECK ((btrim(name) <> ''::text)),
    CONSTRAINT plan_steps_position_check CHECK (("position" > 0)),
    CONSTRAINT plan_steps_rule_count_check CHECK (((rule_count >= 2) AND (rule_count <= 100))),
    CONSTRAINT plan_steps_temperature_max_check CHECK ((temperature_max <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric]))),
    CONSTRAINT plan_steps_temperature_min_check CHECK ((temperature_min <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric])))
);
ALTER TABLE public.plan_steps ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.plan_steps_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.plan_versions (
    id bigint NOT NULL,
    plan_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    title text NOT NULL,
    temperature_unit text NOT NULL,
    humidity_unit text NOT NULL,
    step_count integer NOT NULL,
    published_at timestamp(6) with time zone,
    used_at timestamp(6) with time zone,
    CONSTRAINT plan_versions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT plan_versions_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT plan_versions_humidity_unit_check CHECK ((humidity_unit = '%'::text)),
    CONSTRAINT plan_versions_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT plan_versions_revision_check CHECK ((revision > 0)),
    CONSTRAINT plan_versions_step_count_check CHECK (((step_count >= 1) AND (step_count <= 1000))),
    CONSTRAINT plan_versions_temperature_unit_check CHECK ((temperature_unit = '°C'::text)),
    CONSTRAINT plan_versions_title_check CHECK ((btrim(title) <> ''::text))
);
ALTER TABLE public.plan_versions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.plan_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.plans ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.plans_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.production_commands ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.production_commands_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.sensor_changes (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    sensor_id bigint NOT NULL,
    revision integer NOT NULL,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    operation text NOT NULL,
    before_state jsonb,
    after_state jsonb NOT NULL,
    CONSTRAINT sensor_changes_after_state_check CHECK ((jsonb_typeof(after_state) = 'object'::text)),
    CONSTRAINT sensor_changes_before_state_check CHECK ((jsonb_typeof(before_state) = 'object'::text)),
    CONSTRAINT sensor_changes_check CHECK (((operation = 'created'::text) = (before_state IS NULL))),
    CONSTRAINT sensor_changes_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT sensor_changes_operation_check CHECK ((operation = ANY (ARRAY['created'::text, 'renamed'::text, 'archived'::text, 'restored'::text]))),
    CONSTRAINT sensor_changes_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT sensor_changes_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.sensor_changes ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sensor_changes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.sensor_native_statistics (
    sensor_id bigint NOT NULL,
    starts_at timestamp with time zone NOT NULL,
    source_epoch_id bigint NOT NULL,
    mean numeric NOT NULL,
    minimum numeric,
    maximum numeric,
    unit text NOT NULL,
    generated_at timestamp with time zone NOT NULL,
    received_at timestamp with time zone DEFAULT now() NOT NULL,
    payload_sha256 bytea NOT NULL,
    CONSTRAINT sensor_native_statistics_check CHECK (((starts_at + '00:05:00'::interval) <= generated_at)),
    CONSTRAINT sensor_native_statistics_check1 CHECK (((minimum IS NULL) OR (maximum IS NULL) OR (minimum <= maximum))),
    CONSTRAINT sensor_native_statistics_starts_at_check CHECK ((starts_at = date_bin('00:05:00'::interval, starts_at, '1970-01-01 00:00:00+00'::timestamp with time zone))),
    CONSTRAINT sensor_native_statistics_unit_check CHECK ((unit = ANY (ARRAY['°C'::text, '%'::text])))
);
CREATE TABLE public.sensor_reading_windows (
    id bigint NOT NULL,
    sensor_id bigint NOT NULL,
    starts_at timestamp with time zone NOT NULL,
    sample_count bigint NOT NULL,
    numeric_count bigint NOT NULL,
    value_sum numeric NOT NULL,
    minimum numeric,
    maximum numeric,
    first_observed_at timestamp with time zone NOT NULL,
    last_observed_at timestamp with time zone NOT NULL,
    lane text DEFAULT 'history'::text NOT NULL,
    generated_at timestamp with time zone NOT NULL,
    revision bigint DEFAULT 1 NOT NULL,
    CONSTRAINT sensor_reading_windows_check CHECK (((numeric_count >= 0) AND (numeric_count <= sample_count))),
    CONSTRAINT sensor_reading_windows_check1 CHECK (((first_observed_at >= starts_at) AND (first_observed_at <= last_observed_at) AND (last_observed_at < (starts_at + '00:05:00'::interval)))),
    CONSTRAINT sensor_reading_windows_check2 CHECK ((((numeric_count = 0) AND (minimum IS NULL) AND (maximum IS NULL) AND (value_sum = (0)::numeric)) OR ((numeric_count > 0) AND (minimum IS NOT NULL) AND (maximum IS NOT NULL) AND (minimum <= maximum) AND (((value_sum / (numeric_count)::numeric) >= minimum) AND ((value_sum / (numeric_count)::numeric) <= maximum))))),
    CONSTRAINT sensor_reading_windows_lane_check CHECK ((lane = ANY (ARRAY['history'::text, 'live'::text]))),
    CONSTRAINT sensor_reading_windows_maximum_check CHECK ((maximum <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric]))),
    CONSTRAINT sensor_reading_windows_minimum_check CHECK ((minimum <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric]))),
    CONSTRAINT sensor_reading_windows_revision_check CHECK ((revision > 0)),
    CONSTRAINT sensor_reading_windows_sample_count_check CHECK ((sample_count > 0)),
    CONSTRAINT sensor_reading_windows_starts_at_check CHECK ((starts_at = date_bin('00:05:00'::interval, starts_at, '1970-01-01 00:00:00+00'::timestamp with time zone))),
    CONSTRAINT sensor_reading_windows_value_sum_check CHECK ((value_sum <> ALL (ARRAY['NaN'::numeric, 'Infinity'::numeric, '-Infinity'::numeric])))
);
CREATE TABLE public.sensors (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    entity_key text NOT NULL,
    metric text NOT NULL,
    name text NOT NULL,
    created_at timestamp(6) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    archived_at timestamp(6) with time zone,
    catalogue_revision integer DEFAULT 0 NOT NULL,
    CONSTRAINT sensors_catalogue_revision_check CHECK ((catalogue_revision >= 0)),
    CONSTRAINT sensors_entity_key_check CHECK ((btrim(entity_key) <> ''::text)),
    CONSTRAINT sensors_metric_check CHECK ((metric = ANY (ARRAY['temperature'::text, 'humidity'::text]))),
    CONSTRAINT sensors_name_check CHECK ((btrim(name) <> ''::text))
);
CREATE VIEW public.sensor_reading_window_values AS
 SELECT w.id,
    w.sensor_id,
    w.starts_at,
    w.sample_count,
    w.numeric_count,
    w.value_sum,
    w.minimum,
    w.maximum,
    w.first_observed_at,
    w.last_observed_at,
    w.lane,
    w.generated_at,
    w.revision,
    (w.starts_at + '00:05:00'::interval) AS ends_at,
    (w.value_sum / (NULLIF(w.numeric_count, 0))::numeric) AS mean,
    (w.sample_count - w.numeric_count) AS invalid_count,
        CASE s.metric
            WHEN 'temperature'::text THEN '°C'::text
            ELSE '%'::text
        END AS unit,
    s.source_id,
    s.metric
   FROM (public.sensor_reading_windows w
     JOIN public.sensors s ON ((s.id = w.sensor_id)));
CREATE VIEW public.sensor_historical_windows AS
 SELECT w.id,
    w.sensor_id,
    w.starts_at,
    w.sample_count,
    w.numeric_count,
    w.value_sum,
    w.minimum,
    w.maximum,
    w.first_observed_at,
    w.last_observed_at,
    w.lane,
    w.generated_at,
    w.revision,
    w.ends_at,
    w.mean,
    w.invalid_count,
    w.unit,
    w.source_id,
    w.metric
   FROM public.sensor_reading_window_values w
UNION ALL
 SELECT NULL::bigint AS id,
    n.sensor_id,
    n.starts_at,
    NULL::bigint AS sample_count,
    NULL::bigint AS numeric_count,
    NULL::numeric AS value_sum,
    n.minimum,
    n.maximum,
    NULL::timestamp with time zone AS first_observed_at,
    NULL::timestamp with time zone AS last_observed_at,
    'ha_statistics'::text AS lane,
    n.generated_at,
    (1)::bigint AS revision,
    (n.starts_at + '00:05:00'::interval) AS ends_at,
    n.mean,
    NULL::bigint AS invalid_count,
    n.unit,
    s.source_id,
    s.metric
   FROM (public.sensor_native_statistics n
     JOIN public.sensors s ON ((s.id = n.sensor_id)))
  WHERE (NOT (EXISTS ( SELECT 1
           FROM public.sensor_reading_windows w
          WHERE ((w.sensor_id = n.sensor_id) AND (w.starts_at = n.starts_at)))));
CREATE TABLE public.sensor_mapping_intervals (
    id bigint NOT NULL,
    revision_id bigint NOT NULL,
    chamber_id bigint NOT NULL,
    starts_at timestamp(6) with time zone,
    ends_at timestamp(6) with time zone,
    "position" integer NOT NULL,
    certainty text NOT NULL,
    evidence_note text NOT NULL,
    CONSTRAINT sensor_mapping_intervals_certainty_check CHECK ((certainty = ANY (ARRAY['recorded'::text, 'confirmed'::text, 'uncertain'::text]))),
    CONSTRAINT sensor_mapping_intervals_check CHECK ((isfinite(ends_at) AND (ends_at > starts_at))),
    CONSTRAINT sensor_mapping_intervals_evidence_note_check CHECK ((btrim(evidence_note) <> ''::text)),
    CONSTRAINT sensor_mapping_intervals_position_check CHECK (("position" > 0)),
    CONSTRAINT sensor_mapping_intervals_starts_at_check CHECK (isfinite(starts_at))
);
ALTER TABLE public.sensor_mapping_intervals ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sensor_mapping_intervals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.sensor_mapping_revisions (
    id bigint NOT NULL,
    sensor_id bigint NOT NULL,
    revision integer NOT NULL,
    previous_id bigint,
    previous_revision integer GENERATED ALWAYS AS ((revision - 1)) STORED,
    command_id uuid NOT NULL,
    command_payload jsonb NOT NULL,
    actor_id bigint NOT NULL,
    recorded_at timestamp(6) with time zone NOT NULL,
    reason text NOT NULL,
    sealed_at timestamp(6) with time zone,
    CONSTRAINT sensor_mapping_revisions_check CHECK ((((revision = 1) AND (previous_id IS NULL)) OR ((revision > 1) AND (previous_id IS NOT NULL)))),
    CONSTRAINT sensor_mapping_revisions_command_payload_check CHECK ((jsonb_typeof(command_payload) = 'object'::text)),
    CONSTRAINT sensor_mapping_revisions_reason_check CHECK ((btrim(reason) <> ''::text)),
    CONSTRAINT sensor_mapping_revisions_revision_check CHECK ((revision > 0))
);
ALTER TABLE public.sensor_mapping_revisions ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sensor_mapping_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.sensor_reading_windows ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sensor_reading_windows_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE public.sensors ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sensors_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.source_epochs (
    id bigint NOT NULL,
    source_id bigint NOT NULL,
    epoch_key text NOT NULL,
    recorded_at timestamp(6) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    CONSTRAINT source_epochs_epoch_key_check CHECK ((btrim(epoch_key) <> ''::text))
);
ALTER TABLE public.source_epochs ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.source_epochs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.sources (
    id bigint NOT NULL,
    installation_key uuid NOT NULL,
    name text NOT NULL,
    created_at timestamp(6) with time zone DEFAULT CURRENT_TIMESTAMP NOT NULL,
    archived_at timestamp(6) with time zone,
    CONSTRAINT sources_name_check CHECK ((btrim(name) <> ''::text))
);
ALTER TABLE public.sources ALTER COLUMN id ADD GENERATED BY DEFAULT AS IDENTITY (
    SEQUENCE NAME public.sources_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
ALTER TABLE ONLY public.failed_jobs ALTER COLUMN id SET DEFAULT nextval('public.failed_jobs_id_seq'::regclass);
ALTER TABLE ONLY public.jobs ALTER COLUMN id SET DEFAULT nextval('public.jobs_id_seq'::regclass);
ALTER TABLE ONLY public.migrations ALTER COLUMN id SET DEFAULT nextval('public.migrations_id_seq'::regclass);
ALTER TABLE ONLY public.actors
    ADD CONSTRAINT actors_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.alert_corrections
    ADD CONSTRAINT alert_corrections_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.alert_rule_versions
    ADD CONSTRAINT alert_rule_versions_chamber_id_revision_key UNIQUE (chamber_id, revision);
ALTER TABLE ONLY public.alert_rule_versions
    ADD CONSTRAINT alert_rule_versions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.alert_rule_versions
    ADD CONSTRAINT alert_rule_versions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_incident_id_key UNIQUE (incident_id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_token_sha256_key UNIQUE (token_sha256);
ALTER TABLE ONLY public.cache_locks
    ADD CONSTRAINT cache_locks_pkey PRIMARY KEY (key);
ALTER TABLE ONLY public.cache
    ADD CONSTRAINT cache_pkey PRIMARY KEY (key);
ALTER TABLE ONLY public.capture_events
    ADD CONSTRAINT capture_events_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.capture_events
    ADD CONSTRAINT capture_events_source_epoch_id_event_key_key UNIQUE (source_epoch_id, event_key);
ALTER TABLE ONLY public.chamber_changes
    ADD CONSTRAINT chamber_changes_chamber_id_revision_key UNIQUE (chamber_id, revision);
ALTER TABLE ONLY public.chamber_changes
    ADD CONSTRAINT chamber_changes_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.chamber_changes
    ADD CONSTRAINT chamber_changes_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.chamber_controls
    ADD CONSTRAINT chamber_controls_pkey PRIMARY KEY (chamber_id);
ALTER TABLE ONLY public.chamber_plan_intervals
    ADD CONSTRAINT chamber_plan_intervals_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.chamber_plan_intervals
    ADD CONSTRAINT chamber_plan_intervals_revision_id_starts_at_key UNIQUE (revision_id, starts_at);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revision_chamber UNIQUE (id, chamber_id);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_chamber_id_command_id_key UNIQUE (chamber_id, command_id);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_chamber_id_revision_key UNIQUE (chamber_id, revision);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_id_chamber_id_revision_key UNIQUE (id, chamber_id, revision);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.chamber_setpoint_history
    ADD CONSTRAINT chamber_setpoint_history_chamber_id_revision_key UNIQUE (chamber_id, revision);
ALTER TABLE ONLY public.chamber_setpoint_history
    ADD CONSTRAINT chamber_setpoint_history_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.chamber_setpoint_lots
    ADD CONSTRAINT chamber_setpoint_lots_pkey PRIMARY KEY (history_id, lot_id);
ALTER TABLE ONLY public.chambers
    ADD CONSTRAINT chambers_code_key UNIQUE (code);
ALTER TABLE ONLY public.chambers
    ADD CONSTRAINT chambers_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.deviation_incident_links
    ADD CONSTRAINT deviation_incident_links_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.deviation_work
    ADD CONSTRAINT deviation_work_pkey PRIMARY KEY (chamber_id);
ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_job_id_unique UNIQUE (job_id);
ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_id_incident_id_action_id_revision_key UNIQUE (id, incident_id, action_id, revision);
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_incident_id_action_id_revision_key UNIQUE (incident_id, action_id, revision);
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.incident_categories
    ADD CONSTRAINT incident_categories_code_automatic_key UNIQUE (code, automatic);
ALTER TABLE ONLY public.incident_categories
    ADD CONSTRAINT incident_categories_pkey PRIMARY KEY (code);
ALTER TABLE ONLY public.incident_deletions
    ADD CONSTRAINT incident_deletions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.incident_deletions
    ADD CONSTRAINT incident_deletions_pkey PRIMARY KEY (incident_id);
ALTER TABLE ONLY public.incident_findings
    ADD CONSTRAINT incident_findings_pkey PRIMARY KEY (revision_id, portion_id);
ALTER TABLE ONLY public.incident_lots
    ADD CONSTRAINT incident_lots_pkey PRIMARY KEY (revision_id, lot_id);
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_id_incident_id_revision_key UNIQUE (id, incident_id, revision);
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_incident_id_revision_key UNIQUE (incident_id, revision);
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_detection_key_key UNIQUE (detection_key);
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_manual_id_key UNIQUE (manual_id);
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.job_batch_jobs
    ADD CONSTRAINT job_batch_jobs_pkey PRIMARY KEY (batch_id, job_id);
ALTER TABLE ONLY public.job_batches
    ADD CONSTRAINT job_batches_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_history_revisions
    ADD CONSTRAINT lot_history_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_history_revisions
    ADD CONSTRAINT lot_history_revisions_lot_id_revision_key UNIQUE (lot_id, revision);
ALTER TABLE ONLY public.lot_history_revisions
    ADD CONSTRAINT lot_history_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_id_lot_id_revision_key UNIQUE (id, lot_id, revision);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_lot_id_revision_key UNIQUE (lot_id, revision);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.lot_intake_transfers
    ADD CONSTRAINT lot_intake_transfers_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_intake_transfers
    ADD CONSTRAINT lot_intake_transfers_pkey PRIMARY KEY (lot_id);
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_pkey PRIMARY KEY (lot_id);
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_id_lot_id_key UNIQUE (id, lot_id);
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_lot_id_key UNIQUE (lot_id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_pkey PRIMARY KEY (registration_id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_revision_id_key UNIQUE (revision_id);
ALTER TABLE ONLY public.lot_registration_revisions
    ADD CONSTRAINT lot_registration_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_registration_revisions
    ADD CONSTRAINT lot_registration_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_registration_revisions
    ADD CONSTRAINT lot_registration_revisions_registration_id_revision_key UNIQUE (registration_id, revision);
ALTER TABLE ONLY public.lot_registrations
    ADD CONSTRAINT lot_registrations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_id_lot_id_key UNIQUE (id, lot_id);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_id_lot_id_revision_key UNIQUE (id, lot_id, revision);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_lot_id_revision_key UNIQUE (lot_id, revision);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.lots
    ADD CONSTRAINT lots_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.lots
    ADD CONSTRAINT lots_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.manual_setpoint_endings
    ADD CONSTRAINT manual_setpoint_endings_pkey PRIMARY KEY (manual_id);
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_id_chamber_id_key UNIQUE (id, chamber_id);
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.migrations
    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_id_movement_id_revision_key UNIQUE (id, movement_id, revision);
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_movement_id_revision_key UNIQUE (movement_id, revision);
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.plan_deviation_rules
    ADD CONSTRAINT plan_deviation_rules_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.plan_deviation_rules
    ADD CONSTRAINT plan_deviation_rules_step_id_position_key UNIQUE (step_id, "position");
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_plan_id_command_id_key UNIQUE (plan_id, command_id);
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_plan_id_name_revision_key UNIQUE (plan_id, name_revision);
ALTER TABLE ONLY public.plan_steps
    ADD CONSTRAINT plan_steps_id_version_id_key UNIQUE (id, version_id);
ALTER TABLE ONLY public.plan_steps
    ADD CONSTRAINT plan_steps_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.plan_steps
    ADD CONSTRAINT plan_steps_version_id_position_key UNIQUE (version_id, "position");
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_id_plan_id_revision_key UNIQUE (id, plan_id, revision);
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_plan_id_command_id_key UNIQUE (plan_id, command_id);
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_plan_id_revision_key UNIQUE (plan_id, revision);
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.plans
    ADD CONSTRAINT plans_chamber_id_key UNIQUE (chamber_id);
ALTER TABLE ONLY public.plans
    ADD CONSTRAINT plans_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.plans
    ADD CONSTRAINT plans_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.portion_consumptions
    ADD CONSTRAINT portion_consumptions_pkey PRIMARY KEY (portion_id);
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT portion_lot_identity UNIQUE (id, lot_id);
ALTER TABLE ONLY public.production_commands
    ADD CONSTRAINT production_commands_command_id_key UNIQUE (command_id);
ALTER TABLE ONLY public.production_commands
    ADD CONSTRAINT production_commands_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensor_changes
    ADD CONSTRAINT sensor_changes_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensor_changes
    ADD CONSTRAINT sensor_changes_sensor_id_revision_key UNIQUE (sensor_id, revision);
ALTER TABLE ONLY public.sensor_changes
    ADD CONSTRAINT sensor_changes_source_id_command_id_key UNIQUE (source_id, command_id);
ALTER TABLE ONLY public.sensor_mapping_intervals
    ADD CONSTRAINT sensor_mapping_intervals_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensor_mapping_intervals
    ADD CONSTRAINT sensor_mapping_intervals_revision_id_starts_at_key UNIQUE (revision_id, starts_at);
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_id_sensor_id_revision_key UNIQUE (id, sensor_id, revision);
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_previous_id_key UNIQUE (previous_id);
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_sensor_id_command_id_key UNIQUE (sensor_id, command_id);
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_sensor_id_revision_key UNIQUE (sensor_id, revision);
ALTER TABLE ONLY public.sensor_native_statistics
    ADD CONSTRAINT sensor_native_statistics_pkey PRIMARY KEY (sensor_id, starts_at);
ALTER TABLE ONLY public.sensor_reading_windows
    ADD CONSTRAINT sensor_reading_windows_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensor_reading_windows
    ADD CONSTRAINT sensor_reading_windows_sensor_id_starts_at_key UNIQUE (sensor_id, starts_at);
ALTER TABLE ONLY public.sensors
    ADD CONSTRAINT sensors_id_source_id_key UNIQUE (id, source_id);
ALTER TABLE ONLY public.sensors
    ADD CONSTRAINT sensors_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sensors
    ADD CONSTRAINT sensors_source_id_entity_key_key UNIQUE (source_id, entity_key);
ALTER TABLE ONLY public.source_epochs
    ADD CONSTRAINT source_epochs_id_source_id_key UNIQUE (id, source_id);
ALTER TABLE ONLY public.source_epochs
    ADD CONSTRAINT source_epochs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.source_epochs
    ADD CONSTRAINT source_epochs_source_id_epoch_key_key UNIQUE (source_id, epoch_key);
ALTER TABLE ONLY public.sources
    ADD CONSTRAINT sources_installation_key_key UNIQUE (installation_key);
ALTER TABLE ONLY public.sources
    ADD CONSTRAINT sources_pkey PRIMARY KEY (id);
CREATE INDEX actors_source ON public.actors USING btree (source_id) WHERE (source_id IS NOT NULL);
CREATE INDEX alert_corrections_by_alert ON public.alert_corrections USING btree (alert_id, id);
CREATE INDEX alerts_chamber ON public.alerts USING btree (chamber_id, ends_at) WHERE (NOT withdrawn);
CREATE INDEX alerts_lot ON public.alerts USING btree (lot_id, id);
CREATE INDEX alerts_sensor ON public.alerts USING btree (sensor_id, id) WHERE (sensor_id IS NOT NULL);
CREATE INDEX api_tokens_actor ON public.api_tokens USING btree (actor_id);
CREATE INDEX cache_expiration_index ON public.cache USING btree (expiration);
CREATE INDEX cache_locks_expiration_index ON public.cache_locks USING btree (expiration);
CREATE INDEX capture_events_sensor ON public.capture_events USING btree (sensor_id, received_at, id) WHERE (sensor_id IS NOT NULL);
CREATE INDEX capture_events_source ON public.capture_events USING btree (source_id, received_at, id);
CREATE INDEX chamber_plan_intervals_version ON public.chamber_plan_intervals USING btree (plan_version_id);
CREATE INDEX chamber_setpoint_lots_lot ON public.chamber_setpoint_lots USING btree (lot_id, history_id);
CREATE UNIQUE INDEX chambers_single_terminal ON public.chambers USING btree (kind) WHERE (kind = 'terminal'::text);
CREATE INDEX failed_jobs_connection_queue_failed_at_index ON public.failed_jobs USING btree (connection, queue, failed_at);
CREATE INDEX incident_lots_lot ON public.incident_lots USING btree (lot_id, revision_id);
CREATE INDEX incidents_chamber ON public.incidents USING btree (chamber_id, id);
CREATE INDEX incidents_scope ON public.incidents USING btree (scope_key, id);
CREATE INDEX jobs_queue_id_index ON public.jobs USING btree (queue, id);
CREATE INDEX lot_intakes_due ON public.lot_intakes USING btree (due_on, lot_id);
CREATE INDEX lot_portions_chamber ON public.lot_portions USING btree (chamber_id, lot_id);
CREATE INDEX lot_portions_command ON public.lot_portions USING btree (command_id);
CREATE INDEX lot_portions_lot ON public.lot_portions USING btree (lot_id, id);
CREATE INDEX manual_setpoints_chamber ON public.manual_setpoints USING btree (chamber_id, id);
CREATE INDEX movement_revisions_root ON public.movement_revisions USING btree (root_command_id);
CREATE INDEX plan_deviation_rules_version ON public.plan_deviation_rules USING btree (version_id);
CREATE UNIQUE INDEX plans_template_code ON public.plans USING btree (code) WHERE (chamber_id IS NULL);
CREATE INDEX portion_consumptions_command ON public.portion_consumptions USING btree (command_id);
CREATE INDEX sensor_mapping_intervals_chamber ON public.sensor_mapping_intervals USING btree (chamber_id, starts_at);
CREATE TRIGGER actors_immutable BEFORE DELETE OR UPDATE ON public.actors FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER actors_no_truncate BEFORE TRUNCATE ON public.actors FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER alert_corrections_immutable BEFORE DELETE OR UPDATE ON public.alert_corrections FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER alert_rules_immutable BEFORE DELETE OR UPDATE ON public.alert_rule_versions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER capture_events_immutable BEFORE DELETE OR UPDATE ON public.capture_events FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER capture_events_no_truncate BEFORE TRUNCATE ON public.capture_events FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chamber_changes_immutable BEFORE DELETE OR UPDATE ON public.chamber_changes FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chamber_changes_no_truncate BEFORE TRUNCATE ON public.chamber_changes FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chamber_identity BEFORE UPDATE ON public.chambers FOR EACH ROW EXECUTE FUNCTION public.protect_chamber_identity();
CREATE TRIGGER chamber_plan_interval_guard BEFORE INSERT ON public.chamber_plan_intervals FOR EACH ROW EXECUTE FUNCTION public.guard_chamber_plan_interval();
CREATE TRIGGER chamber_plan_intervals_immutable BEFORE DELETE OR UPDATE ON public.chamber_plan_intervals FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chamber_plan_intervals_no_truncate BEFORE TRUNCATE ON public.chamber_plan_intervals FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chamber_plan_revision_guard BEFORE INSERT OR DELETE OR UPDATE ON public.chamber_plan_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_chamber_plan_revision();
CREATE TRIGGER chamber_plan_revisions_no_truncate BEFORE TRUNCATE ON public.chamber_plan_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER chamber_plan_sealed AFTER INSERT OR UPDATE ON public.chamber_plan_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_chamber_plan_sealed();
CREATE TRIGGER chambers_no_delete BEFORE DELETE ON public.chambers FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER chambers_no_truncate BEFORE TRUNCATE ON public.chambers FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER consumptions_guard BEFORE INSERT ON public.portion_consumptions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER consumptions_immutable BEFORE DELETE OR UPDATE ON public.portion_consumptions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER consumptions_no_truncate BEFORE TRUNCATE ON public.portion_consumptions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER deviation_links_immutable BEFORE DELETE OR UPDATE ON public.deviation_incident_links FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER deviation_links_no_truncate BEFORE TRUNCATE ON public.deviation_incident_links FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER deviation_work_guard BEFORE DELETE OR UPDATE ON public.deviation_work FOR EACH ROW EXECUTE FUNCTION public.guard_deviation_work();
CREATE TRIGGER deviation_work_no_truncate BEFORE TRUNCATE ON public.deviation_work FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER deviations_consumptions AFTER INSERT ON public.portion_consumptions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER deviations_history AFTER INSERT ON public.lot_history_revisions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER deviations_lots AFTER INSERT ON public.lot_revisions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER deviations_mapping AFTER UPDATE OF sealed_at ON public.sensor_mapping_revisions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER deviations_plans AFTER UPDATE OF sealed_at ON public.chamber_plan_revisions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER deviations_portions AFTER INSERT ON public.lot_portions FOR EACH ROW EXECUTE FUNCTION public.request_route_evaluations();
CREATE TRIGGER incident_actions_guard BEFORE INSERT ON public.incident_action_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER incident_actions_immutable BEFORE DELETE OR UPDATE ON public.incident_action_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_actions_no_truncate BEFORE TRUNCATE ON public.incident_action_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER incident_complete AFTER INSERT ON public.incidents DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_incident_sealed();
CREATE TRIGGER incident_deletions_guard BEFORE INSERT ON public.incident_deletions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER incident_deletions_immutable BEFORE DELETE OR UPDATE ON public.incident_deletions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_deletions_no_truncate BEFORE TRUNCATE ON public.incident_deletions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_findings_guard BEFORE INSERT ON public.incident_findings FOR EACH ROW EXECUTE FUNCTION public.guard_incident_child();
CREATE TRIGGER incident_findings_immutable BEFORE DELETE OR UPDATE ON public.incident_findings FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_findings_no_truncate BEFORE TRUNCATE ON public.incident_findings FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_lots_guard BEFORE INSERT ON public.incident_lots FOR EACH ROW EXECUTE FUNCTION public.guard_incident_child();
CREATE TRIGGER incident_lots_immutable BEFORE DELETE OR UPDATE ON public.incident_lots FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incident_lots_no_truncate BEFORE TRUNCATE ON public.incident_lots FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER incident_revision_complete AFTER INSERT ON public.incident_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_incident_revision_sealed();
CREATE TRIGGER incident_revision_guard BEFORE INSERT OR DELETE OR UPDATE ON public.incident_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_incident_revision();
CREATE TRIGGER incident_revisions_no_truncate BEFORE TRUNCATE ON public.incident_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incidents_immutable BEFORE DELETE OR UPDATE ON public.incidents FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER incidents_no_truncate BEFORE TRUNCATE ON public.incidents FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER intake_lot_revision_complete AFTER INSERT ON public.lot_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_intake();
CREATE CONSTRAINT TRIGGER intake_movement_revision_complete AFTER INSERT ON public.movement_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_intake();
CREATE CONSTRAINT TRIGGER intake_revision_complete AFTER INSERT ON public.lot_intake_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_intake_revision_command();
CREATE CONSTRAINT TRIGGER intake_revision_route_complete AFTER INSERT ON public.lot_intake_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_intake();
CREATE TRIGGER intake_revision_seal BEFORE UPDATE OF receipt ON public.production_commands FOR EACH ROW EXECUTE FUNCTION public.check_intake_revision();
CREATE CONSTRAINT TRIGGER intake_route_complete AFTER INSERT ON public.lot_intakes DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_intake();
CREATE CONSTRAINT TRIGGER intake_transfer_route_complete AFTER INSERT ON public.lot_intake_transfers DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_intake();
CREATE TRIGGER lot_history_guard BEFORE INSERT ON public.lot_history_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lot_history_immutable BEFORE DELETE OR UPDATE ON public.lot_history_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_history_no_truncate BEFORE TRUNCATE ON public.lot_history_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intake_revisions_guard BEFORE INSERT ON public.lot_intake_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lot_intake_revisions_immutable BEFORE DELETE OR UPDATE ON public.lot_intake_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intake_revisions_no_truncate BEFORE TRUNCATE ON public.lot_intake_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intake_transfers_guard BEFORE INSERT ON public.lot_intake_transfers FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lot_intake_transfers_immutable BEFORE DELETE OR UPDATE ON public.lot_intake_transfers FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intake_transfers_no_truncate BEFORE TRUNCATE ON public.lot_intake_transfers FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intakes_guard BEFORE INSERT ON public.lot_intakes FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lot_intakes_immutable BEFORE DELETE OR UPDATE ON public.lot_intakes FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_intakes_no_truncate BEFORE TRUNCATE ON public.lot_intakes FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER lot_revision_complete AFTER INSERT ON public.lot_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_lot_revision_command();
CREATE TRIGGER lot_revision_guard BEFORE INSERT ON public.lot_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lot_revision_seal BEFORE UPDATE OF receipt ON public.production_commands FOR EACH ROW EXECUTE FUNCTION public.check_lot_revision();
CREATE TRIGGER lot_revisions_immutable BEFORE DELETE OR UPDATE ON public.lot_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lot_revisions_no_truncate BEFORE TRUNCATE ON public.lot_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lots_guard BEFORE INSERT ON public.lots FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER lots_immutable BEFORE DELETE OR UPDATE ON public.lots FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER lots_no_truncate BEFORE TRUNCATE ON public.lots FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER manual_endings_immutable BEFORE DELETE OR UPDATE ON public.manual_setpoint_endings FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER manual_endings_no_truncate BEFORE TRUNCATE ON public.manual_setpoint_endings FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER manual_setpoints_immutable BEFORE DELETE OR UPDATE ON public.manual_setpoints FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER manual_setpoints_no_truncate BEFORE TRUNCATE ON public.manual_setpoints FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER manuals_guard BEFORE INSERT ON public.manual_setpoints FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER movement_correction_seal BEFORE UPDATE OF receipt ON public.production_commands FOR EACH ROW EXECUTE FUNCTION public.check_movement_correction();
CREATE TRIGGER movement_revision_guard BEFORE INSERT ON public.movement_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER movement_revisions_immutable BEFORE DELETE OR UPDATE ON public.movement_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER movement_revisions_no_truncate BEFORE TRUNCATE ON public.movement_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plan_edits_immutable BEFORE DELETE OR UPDATE ON public.plan_edits FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plan_edits_no_truncate BEFORE TRUNCATE ON public.plan_edits FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plan_rules_changes BEFORE DELETE OR UPDATE ON public.plan_deviation_rules FOR EACH ROW EXECUTE FUNCTION public.guard_plan_child();
CREATE TRIGGER plan_rules_guard BEFORE INSERT ON public.plan_deviation_rules FOR EACH ROW EXECUTE FUNCTION public.guard_plan_child();
CREATE TRIGGER plan_rules_no_truncate BEFORE TRUNCATE ON public.plan_deviation_rules FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plan_steps_changes BEFORE DELETE OR UPDATE ON public.plan_steps FOR EACH ROW EXECUTE FUNCTION public.guard_plan_child();
CREATE TRIGGER plan_steps_guard BEFORE INSERT ON public.plan_steps FOR EACH ROW EXECUTE FUNCTION public.guard_plan_child();
CREATE TRIGGER plan_steps_no_truncate BEFORE TRUNCATE ON public.plan_steps FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plan_version_guard BEFORE INSERT OR DELETE OR UPDATE ON public.plan_versions FOR EACH ROW EXECUTE FUNCTION public.guard_plan_version();
CREATE CONSTRAINT TRIGGER plan_version_published AFTER INSERT OR UPDATE ON public.plan_versions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_plan_published();
CREATE TRIGGER plan_versions_no_truncate BEFORE TRUNCATE ON public.plan_versions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plans_identity BEFORE UPDATE ON public.plans FOR EACH ROW EXECUTE FUNCTION public.protect_plan_identity();
CREATE TRIGGER plans_no_delete BEFORE DELETE ON public.plans FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER plans_no_truncate BEFORE TRUNCATE ON public.plans FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER portions_guard BEFORE INSERT ON public.lot_portions FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER portions_immutable BEFORE DELETE OR UPDATE ON public.lot_portions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER portions_no_truncate BEFORE TRUNCATE ON public.lot_portions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER production_command_guard BEFORE INSERT OR DELETE OR UPDATE ON public.production_commands FOR EACH ROW EXECUTE FUNCTION public.guard_production_command();
CREATE CONSTRAINT TRIGGER production_command_sealed AFTER INSERT OR UPDATE ON public.production_commands DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_production_sealed();
CREATE TRIGGER production_commands_no_truncate BEFORE TRUNCATE ON public.production_commands FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER production_route_complete AFTER INSERT OR UPDATE ON public.production_commands DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_valid_lot_route();
CREATE TRIGGER registration_publications_guard BEFORE INSERT ON public.lot_registration_publications FOR EACH ROW EXECUTE FUNCTION public.guard_production_child();
CREATE TRIGGER registration_publications_immutable BEFORE DELETE OR UPDATE ON public.lot_registration_publications FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER registration_publications_no_truncate BEFORE TRUNCATE ON public.lot_registration_publications FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER registration_revisions_immutable BEFORE DELETE OR UPDATE ON public.lot_registration_revisions FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER registration_revisions_no_truncate BEFORE TRUNCATE ON public.lot_registration_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER sensor_changes_immutable BEFORE DELETE OR UPDATE ON public.sensor_changes FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER sensor_changes_no_truncate BEFORE TRUNCATE ON public.sensor_changes FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER sensor_identity BEFORE UPDATE ON public.sensors FOR EACH ROW EXECUTE FUNCTION public.protect_sensor_identity();
CREATE TRIGGER sensor_mapping_interval_guard BEFORE INSERT ON public.sensor_mapping_intervals FOR EACH ROW EXECUTE FUNCTION public.guard_sensor_mapping_interval();
CREATE TRIGGER sensor_mapping_intervals_immutable BEFORE DELETE OR UPDATE ON public.sensor_mapping_intervals FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER sensor_mapping_intervals_no_truncate BEFORE TRUNCATE ON public.sensor_mapping_intervals FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER sensor_mapping_revision_guard BEFORE INSERT OR DELETE OR UPDATE ON public.sensor_mapping_revisions FOR EACH ROW EXECUTE FUNCTION public.guard_sensor_mapping_revision();
CREATE TRIGGER sensor_mapping_revisions_no_truncate BEFORE TRUNCATE ON public.sensor_mapping_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER sensor_mapping_sealed AFTER INSERT OR UPDATE ON public.sensor_mapping_revisions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_sensor_mapping_sealed();
CREATE TRIGGER setpoint_history_immutable BEFORE DELETE OR UPDATE ON public.chamber_setpoint_history FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER setpoint_history_no_truncate BEFORE TRUNCATE ON public.chamber_setpoint_history FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER setpoint_lots_immutable BEFORE DELETE OR UPDATE ON public.chamber_setpoint_lots FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER setpoint_lots_no_truncate BEFORE TRUNCATE ON public.chamber_setpoint_lots FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE CONSTRAINT TRIGGER setpoint_participants_complete AFTER INSERT ON public.chamber_setpoint_history DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION public.require_setpoint_participants();
CREATE TRIGGER setpoint_participants_guard BEFORE INSERT ON public.chamber_setpoint_lots FOR EACH ROW EXECUTE FUNCTION public.guard_setpoint_participant();
CREATE TRIGGER source_epochs_immutable BEFORE DELETE OR UPDATE ON public.source_epochs FOR EACH ROW EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER source_epochs_no_truncate BEFORE TRUNCATE ON public.source_epochs FOR EACH STATEMENT EXECUTE FUNCTION public.reject_evidence_change();
CREATE TRIGGER source_identity BEFORE UPDATE ON public.sources FOR EACH ROW EXECUTE FUNCTION public.protect_source_identity();
ALTER TABLE ONLY public.actors
    ADD CONSTRAINT actors_source_id_fkey FOREIGN KEY (source_id) REFERENCES public.sources(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.alert_corrections
    ADD CONSTRAINT alert_corrections_alert_id_fkey FOREIGN KEY (alert_id) REFERENCES public.alerts(id);
ALTER TABLE ONLY public.alert_rule_versions
    ADD CONSTRAINT alert_rule_versions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id);
ALTER TABLE ONLY public.alert_rule_versions
    ADD CONSTRAINT alert_rule_versions_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id);
ALTER TABLE ONLY public.alerts
    ADD CONSTRAINT alerts_sensor_id_fkey FOREIGN KEY (sensor_id) REFERENCES public.sensors(id);
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.capture_events
    ADD CONSTRAINT capture_events_sensor_id_source_id_fkey FOREIGN KEY (sensor_id, source_id) REFERENCES public.sensors(id, source_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.capture_events
    ADD CONSTRAINT capture_events_source_epoch_id_source_id_fkey FOREIGN KEY (source_epoch_id, source_id) REFERENCES public.source_epochs(id, source_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_changes
    ADD CONSTRAINT chamber_changes_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_changes
    ADD CONSTRAINT chamber_changes_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_controls
    ADD CONSTRAINT chamber_controls_active_manual_id_chamber_id_fkey FOREIGN KEY (active_manual_id, chamber_id) REFERENCES public.manual_setpoints(id, chamber_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_controls
    ADD CONSTRAINT chamber_controls_active_manual_id_fkey FOREIGN KEY (active_manual_id) REFERENCES public.manual_setpoints(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_controls
    ADD CONSTRAINT chamber_controls_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_controls
    ADD CONSTRAINT chamber_controls_reference_lot_id_fkey FOREIGN KEY (reference_lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_plan_intervals
    ADD CONSTRAINT chamber_plan_intervals_plan_version_id_fkey FOREIGN KEY (plan_version_id) REFERENCES public.plan_versions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_plan_intervals
    ADD CONSTRAINT chamber_plan_intervals_revision_id_fkey FOREIGN KEY (revision_id) REFERENCES public.chamber_plan_revisions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_plan_revisions
    ADD CONSTRAINT chamber_plan_revisions_previous_id_chamber_id_previous_rev_fkey FOREIGN KEY (previous_id, chamber_id, previous_revision) REFERENCES public.chamber_plan_revisions(id, chamber_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_history
    ADD CONSTRAINT chamber_setpoint_history_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_history
    ADD CONSTRAINT chamber_setpoint_history_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_history
    ADD CONSTRAINT chamber_setpoint_history_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_lots
    ADD CONSTRAINT chamber_setpoint_lots_history_id_fkey FOREIGN KEY (history_id) REFERENCES public.chamber_setpoint_history(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_lots
    ADD CONSTRAINT chamber_setpoint_lots_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.deviation_incident_links
    ADD CONSTRAINT deviation_incident_links_next_incident_id_fkey FOREIGN KEY (next_incident_id) REFERENCES public.incidents(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.deviation_incident_links
    ADD CONSTRAINT deviation_incident_links_previous_incident_id_fkey FOREIGN KEY (previous_incident_id) REFERENCES public.incidents(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.deviation_work
    ADD CONSTRAINT deviation_work_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_action_revisions
    ADD CONSTRAINT incident_action_revisions_previous_id_incident_id_action_i_fkey FOREIGN KEY (previous_id, incident_id, action_id, previous_revision) REFERENCES public.incident_action_revisions(id, incident_id, action_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_deletions
    ADD CONSTRAINT incident_deletions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id);
ALTER TABLE ONLY public.incident_deletions
    ADD CONSTRAINT incident_deletions_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id);
ALTER TABLE ONLY public.incident_findings
    ADD CONSTRAINT incident_findings_portion_id_lot_id_fkey FOREIGN KEY (portion_id, lot_id) REFERENCES public.lot_portions(id, lot_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_findings
    ADD CONSTRAINT incident_findings_revision_id_lot_id_fkey FOREIGN KEY (revision_id, lot_id) REFERENCES public.incident_lots(revision_id, lot_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_findings
    ADD CONSTRAINT incident_findings_setpoint_history_id_fkey FOREIGN KEY (setpoint_history_id) REFERENCES public.chamber_setpoint_history(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_findings
    ADD CONSTRAINT incident_findings_step_id_plan_version_id_fkey FOREIGN KEY (step_id, plan_version_id) REFERENCES public.plan_steps(id, version_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_lots
    ADD CONSTRAINT incident_lots_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_lots
    ADD CONSTRAINT incident_lots_revision_id_fkey FOREIGN KEY (revision_id) REFERENCES public.incident_revisions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_incident_id_fkey FOREIGN KEY (incident_id) REFERENCES public.incidents(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_previous_id_incident_id_previous_revisi_fkey FOREIGN KEY (previous_id, incident_id, previous_revision) REFERENCES public.incident_revisions(id, incident_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incident_revisions
    ADD CONSTRAINT incident_revisions_setpoint_history_id_fkey FOREIGN KEY (setpoint_history_id) REFERENCES public.chamber_setpoint_history(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_category_automatic_fkey FOREIGN KEY (category, automatic) REFERENCES public.incident_categories(code, automatic) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_category_fkey FOREIGN KEY (category) REFERENCES public.incident_categories(code) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_manual_id_chamber_id_fkey FOREIGN KEY (manual_id, chamber_id) REFERENCES public.manual_setpoints(id, chamber_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.incidents
    ADD CONSTRAINT incidents_manual_id_fkey FOREIGN KEY (manual_id) REFERENCES public.manual_setpoints(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_history_revisions
    ADD CONSTRAINT lot_history_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id);
ALTER TABLE ONLY public.lot_history_revisions
    ADD CONSTRAINT lot_history_revisions_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id);
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_destination_id_fkey FOREIGN KEY (destination_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lot_intakes(lot_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intake_revisions
    ADD CONSTRAINT lot_intake_revisions_previous_id_lot_id_previous_revision_fkey FOREIGN KEY (previous_id, lot_id, previous_revision) REFERENCES public.lot_intake_revisions(id, lot_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intake_transfers
    ADD CONSTRAINT lot_intake_transfers_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intake_transfers
    ADD CONSTRAINT lot_intake_transfers_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lot_intakes(lot_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_destination_id_fkey FOREIGN KEY (destination_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_intakes
    ADD CONSTRAINT lot_intakes_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_portions
    ADD CONSTRAINT lot_portions_parent_id_fkey FOREIGN KEY (parent_id) REFERENCES public.lot_portions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_registration_id_fkey FOREIGN KEY (registration_id) REFERENCES public.lot_registrations(id);
ALTER TABLE ONLY public.lot_registration_publications
    ADD CONSTRAINT lot_registration_publications_revision_id_fkey FOREIGN KEY (revision_id) REFERENCES public.lot_registration_revisions(id);
ALTER TABLE ONLY public.lot_registration_revisions
    ADD CONSTRAINT lot_registration_revisions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id);
ALTER TABLE ONLY public.lot_registration_revisions
    ADD CONSTRAINT lot_registration_revisions_registration_id_fkey FOREIGN KEY (registration_id) REFERENCES public.lot_registrations(id);
ALTER TABLE ONLY public.lot_registrations
    ADD CONSTRAINT lot_registrations_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id);
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_lot_id_fkey FOREIGN KEY (lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lot_revisions
    ADD CONSTRAINT lot_revisions_previous_id_lot_id_previous_revision_fkey FOREIGN KEY (previous_id, lot_id, previous_revision) REFERENCES public.lot_revisions(id, lot_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.lots
    ADD CONSTRAINT lots_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoint_endings
    ADD CONSTRAINT manual_setpoint_endings_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoint_endings
    ADD CONSTRAINT manual_setpoint_endings_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoint_endings
    ADD CONSTRAINT manual_setpoint_endings_manual_id_fkey FOREIGN KEY (manual_id) REFERENCES public.manual_setpoints(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_plan_revision_id_chamber_id_fkey FOREIGN KEY (plan_revision_id, chamber_id) REFERENCES public.chamber_plan_revisions(id, chamber_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_plan_revision_id_fkey FOREIGN KEY (plan_revision_id) REFERENCES public.chamber_plan_revisions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_plan_version_id_fkey FOREIGN KEY (plan_version_id) REFERENCES public.plan_versions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_reference_lot_id_fkey FOREIGN KEY (reference_lot_id) REFERENCES public.lots(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_step_id_fkey FOREIGN KEY (step_id) REFERENCES public.plan_steps(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.manual_setpoints
    ADD CONSTRAINT manual_setpoints_step_id_plan_version_id_fkey FOREIGN KEY (step_id, plan_version_id) REFERENCES public.plan_steps(id, version_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_destination_id_fkey FOREIGN KEY (destination_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_input_portion_id_fkey FOREIGN KEY (input_portion_id) REFERENCES public.lot_portions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_movement_id_fkey FOREIGN KEY (movement_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_previous_id_movement_id_previous_revisi_fkey FOREIGN KEY (previous_id, movement_id, previous_revision) REFERENCES public.movement_revisions(id, movement_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.movement_revisions
    ADD CONSTRAINT movement_revisions_root_command_id_fkey FOREIGN KEY (root_command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plan_deviation_rules
    ADD CONSTRAINT plan_deviation_rules_step_id_version_id_fkey FOREIGN KEY (step_id, version_id) REFERENCES public.plan_steps(id, version_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id);
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_plan_id_fkey FOREIGN KEY (plan_id) REFERENCES public.plans(id);
ALTER TABLE ONLY public.plan_edits
    ADD CONSTRAINT plan_edits_version_id_fkey FOREIGN KEY (version_id) REFERENCES public.plan_versions(id);
ALTER TABLE ONLY public.plan_steps
    ADD CONSTRAINT plan_steps_version_id_fkey FOREIGN KEY (version_id) REFERENCES public.plan_versions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_plan_id_fkey FOREIGN KEY (plan_id) REFERENCES public.plans(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plan_versions
    ADD CONSTRAINT plan_versions_previous_id_plan_id_previous_revision_fkey FOREIGN KEY (previous_id, plan_id, previous_revision) REFERENCES public.plan_versions(id, plan_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plans
    ADD CONSTRAINT plans_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.plans
    ADD CONSTRAINT plans_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id);
ALTER TABLE ONLY public.portion_consumptions
    ADD CONSTRAINT portion_consumptions_command_id_fkey FOREIGN KEY (command_id) REFERENCES public.production_commands(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.portion_consumptions
    ADD CONSTRAINT portion_consumptions_portion_id_fkey FOREIGN KEY (portion_id) REFERENCES public.lot_portions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.production_commands
    ADD CONSTRAINT production_commands_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_changes
    ADD CONSTRAINT sensor_changes_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_changes
    ADD CONSTRAINT sensor_changes_sensor_id_source_id_fkey FOREIGN KEY (sensor_id, source_id) REFERENCES public.sensors(id, source_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_mapping_intervals
    ADD CONSTRAINT sensor_mapping_intervals_chamber_id_fkey FOREIGN KEY (chamber_id) REFERENCES public.chambers(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_mapping_intervals
    ADD CONSTRAINT sensor_mapping_intervals_revision_id_fkey FOREIGN KEY (revision_id) REFERENCES public.sensor_mapping_revisions(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_actor_id_fkey FOREIGN KEY (actor_id) REFERENCES public.actors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_previous_id_sensor_id_previous_re_fkey FOREIGN KEY (previous_id, sensor_id, previous_revision) REFERENCES public.sensor_mapping_revisions(id, sensor_id, revision) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_mapping_revisions
    ADD CONSTRAINT sensor_mapping_revisions_sensor_id_fkey FOREIGN KEY (sensor_id) REFERENCES public.sensors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensor_native_statistics
    ADD CONSTRAINT sensor_native_statistics_sensor_id_fkey FOREIGN KEY (sensor_id) REFERENCES public.sensors(id);
ALTER TABLE ONLY public.sensor_native_statistics
    ADD CONSTRAINT sensor_native_statistics_source_epoch_id_fkey FOREIGN KEY (source_epoch_id) REFERENCES public.source_epochs(id);
ALTER TABLE ONLY public.sensor_reading_windows
    ADD CONSTRAINT sensor_reading_windows_sensor_id_fkey FOREIGN KEY (sensor_id) REFERENCES public.sensors(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.sensors
    ADD CONSTRAINT sensors_source_id_fkey FOREIGN KEY (source_id) REFERENCES public.sources(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.chamber_setpoint_lots
    ADD CONSTRAINT setpoint_lot_revision FOREIGN KEY (lot_revision_id, lot_id) REFERENCES public.lot_revisions(id, lot_id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.source_epochs
    ADD CONSTRAINT source_epochs_source_id_fkey FOREIGN KEY (source_id) REFERENCES public.sources(id) ON DELETE RESTRICT;
-- Reference data for an empty installation.
SET LOCAL search_path = public;
INSERT INTO actors(kind,label) VALUES ('system','Production scheduling'), ('system','Condition evaluation');
INSERT INTO actors(id, kind, label) VALUES (-1, 'system', 'Sin atribución');
INSERT INTO incident_categories VALUES
    ('observation','Observación de producción',false),
    ('manual_setpoint','Consigna manual fuera de plan',true),
    ('setpoint_mismatch','Consigna incompatible con la edad',true),
    ('measured_deviation','Desviación medida',true),
    ('coverage_gap','Falta de cobertura',true),
    ('sensor_condition','Condición de sensor',true);
WITH catalog(code, name, archived, kind) AS (VALUES
    ('villarroya-01-01-1', 'ALMACÉN GENERAL', false, 'storage'),
    ('villarroya-01-01-101', '101 Recepcion', false, 'chamber'),
    ('villarroya-01-01-102', '102 Salado', false, 'chamber'),
    ('villarroya-01-01-103', '103 Postsalado/Secado', false, 'chamber'),
    ('villarroya-01-01-104', '104 Secado / Postsalado', false, 'chamber'),
    ('villarroya-01-01-105', '105 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-106', '106 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-107', '107 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-108', '108 Producto terminado', false, 'storage'),
    ('villarroya-01-01-301', '301 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-302', '302 Calentador', false, 'chamber'),
    ('villarroya-01-01-303', '303 Secado Natural/Calentador', false, 'chamber'),
    ('villarroya-01-01-304', '304 Calentador', false, 'chamber'),
    ('villarroya-01-01-305', '305 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-306', '306 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-307', '307 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-308', '308 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-309', '309 Postsalado', false, 'chamber'),
    ('villarroya-01-01-310', '310 Postsalado', false, 'chamber'),
    ('villarroya-01-01-311', '311 Postsalado', false, 'chamber'),
    ('villarroya-01-01-312', '312 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-313', '313 Secadero Natural Grande', false, 'chamber'),
    ('villarroya-01-01-401', '401 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-402', '402 Fuera de uso', true, 'chamber'),
    ('villarroya-01-01-403', '403 Secado Natural/Calentador', false, 'chamber'),
    ('villarroya-01-01-404', '404 Secado Natural/Calentador', false, 'chamber'),
    ('villarroya-01-01-405', '405 Secado Natural/Calentador', false, 'chamber'),
    ('villarroya-01-01-406', '406 Postsalado', false, 'chamber'),
    ('villarroya-01-01-407', '407 Postsalado', false, 'chamber'),
    ('villarroya-01-01-408', '408 Postsalado', false, 'chamber'),
    ('villarroya-01-01-409', '409 Secado Natural', false, 'chamber'),
    ('villarroya-01-01-410', '410 Secado Natural', false, 'chamber'),
    ('villarroya-01-01-411', '411 Secado Natural', false, 'chamber'),
    ('villarroya-01-01-412', '412 Secado Natural', false, 'chamber'),
    ('villarroya-01-01-413', '413 Secado Natural Grande', false, 'chamber'),
    ('villarroya-01-01-501', '501 Cuarto de limpieza', false, 'storage'),
    ('villarroya-01-01-502', '502 Almacenes', false, 'storage'),
    ('finalizado', 'Finalizado', false, 'terminal')
)
INSERT INTO chambers (code, name, kind, archived_at)
SELECT code, name, kind, CASE WHEN archived THEN CURRENT_TIMESTAMP ELSE NULL END
FROM catalog;

INSERT INTO migrations(migration,batch) VALUES ('2026_12_19_000000_production_schema',1);
COMMIT;
