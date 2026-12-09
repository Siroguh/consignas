use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        CREATE OR REPLACE VIEW effective_portions AS
        SELECT p.*, CASE WHEN c.kind = 'receive' THEN COALESCE(i.received_on,c.occurred_on)
            ELSE c.occurred_on END AS starts_on, m.revision_id AS origin_revision_id
        FROM lot_portions p JOIN production_commands c ON c.id = p.command_id
        LEFT JOIN effective_movements m ON m.command_id = p.command_id
        LEFT JOIN effective_lot_intakes i ON i.lot_id = p.lot_id
        WHERE c.kind = 'receive' OR m.movement_id IS NOT NULL;

        CREATE OR REPLACE FUNCTION check_lot_revision() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE correction lot_revisions; received DATE; intake_date DATE;
        BEGIN
            IF NEW.kind <> 'correct_lot' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO correction FROM lot_revisions WHERE command_id = NEW.id;
            IF NOT FOUND THEN RAISE EXCEPTION 'Lot corrections require a complete revision' USING ERRCODE = '23514'; END IF;
            SELECT received_on INTO intake_date FROM effective_lot_intakes WHERE lot_id = correction.lot_id;
            SELECT COALESCE(intake_date,c.occurred_on) INTO received FROM lots l
                JOIN production_commands c ON c.id = l.command_id WHERE l.id = correction.lot_id;
            IF correction.created_on > received OR correction.created_on > NEW.occurred_on
                OR (intake_date IS NOT NULL AND correction.created_on <> intake_date)
                OR EXISTS(SELECT 1 FROM lot_portions WHERE command_id = NEW.id)
                OR EXISTS(SELECT 1 FROM portion_consumptions WHERE command_id = NEW.id)
                OR EXISTS(SELECT 1 FROM lot_revisions r JOIN production_commands c ON c.id = r.command_id
                    WHERE r.id = correction.previous_id AND c.sealed_at IS NULL) THEN
                RAISE EXCEPTION 'Lot corrections preserve reception, quantities and sealed predecessors' USING ERRCODE = '23514';
            END IF;
            PERFORM validate_lot_route(correction.lot_id);
            INSERT INTO work_requests(lot_revision_id) VALUES (correction.id);
            RETURN NEW;
        END;
        $$;

        CREATE FUNCTION validate_lot_intake(lot BIGINT) RETURNS VOID LANGUAGE plpgsql AS $$
        DECLARE intake effective_lot_intakes; movement effective_movements;
        BEGIN
            SELECT * INTO intake FROM effective_lot_intakes WHERE lot_id = lot;
            IF NOT FOUND THEN RETURN; END IF;
            IF NOT EXISTS(SELECT 1 FROM chambers WHERE id = intake.chamber_id AND code = 'villarroya-01-01-102')
                OR NOT EXISTS(SELECT 1 FROM chambers WHERE id = intake.destination_id AND kind = 'chamber')
                OR intake.destination_id = intake.chamber_id
                OR intake.received_on IS DISTINCT FROM (SELECT created_on FROM effective_lots WHERE id = lot) THEN
                RAISE EXCEPTION 'A managed intake preserves its initial date, chamber 102 and processing destination' USING ERRCODE = '23514';
            END IF;
            SELECT m.* INTO movement FROM lot_intake_transfers t
                JOIN effective_movements m ON m.movement_id = t.command_id WHERE t.lot_id = lot;
            IF FOUND AND (
                movement.lot_id <> lot
                OR NOT EXISTS(SELECT 1 FROM lot_portions p WHERE p.id = movement.input_portion_id
                    AND p.command_id = intake.command_id AND p.chamber_id = intake.chamber_id AND p.parent_id IS NULL)
                OR (movement.status = 'corrected' AND (movement.occurred_on IS DISTINCT FROM intake.due_on
                    OR movement.destination_id IS DISTINCT FROM intake.destination_id
                    OR movement.quantity IS DISTINCT FROM (SELECT initial_quantity FROM lots WHERE id = lot)))
                OR (movement.status = 'cancelled' AND movement.occurred_on <> intake.received_on)
            ) THEN
                RAISE EXCEPTION 'The managed transition must follow the complete intake and its derived date' USING ERRCODE = '23514';
            END IF;
            PERFORM validate_lot_route(lot);
        END;
        $$;

        CREATE FUNCTION require_valid_lot_intake() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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
        CREATE CONSTRAINT TRIGGER intake_route_complete AFTER INSERT ON lot_intakes
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_intake();
        CREATE CONSTRAINT TRIGGER intake_revision_route_complete AFTER INSERT ON lot_intake_revisions
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_intake();
        CREATE CONSTRAINT TRIGGER intake_transfer_route_complete AFTER INSERT ON lot_intake_transfers
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_intake();
        CREATE CONSTRAINT TRIGGER intake_lot_revision_complete AFTER INSERT ON lot_revisions
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_intake();
        CREATE CONSTRAINT TRIGGER intake_movement_revision_complete AFTER INSERT ON movement_revisions
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_intake();

        CREATE FUNCTION check_intake_revision() RETURNS TRIGGER LANGUAGE plpgsql AS $$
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
        CREATE TRIGGER intake_revision_seal BEFORE UPDATE OF receipt ON production_commands
            FOR EACH ROW EXECUTE FUNCTION check_intake_revision();
        CREATE FUNCTION require_intake_revision_command() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        BEGIN
            IF NOT EXISTS(SELECT 1 FROM production_commands WHERE id = NEW.command_id
                AND kind = 'correct_intake' AND sealed_at IS NOT NULL) THEN
                RAISE EXCEPTION 'Intake revisions belong to sealed correction commands' USING ERRCODE = '23514';
            END IF;
            RETURN NULL;
        END;
        $$;
        CREATE CONSTRAINT TRIGGER intake_revision_complete AFTER INSERT ON lot_intake_revisions
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_intake_revision_command();
    "#).unprepared().await?;
    Ok(())
}
