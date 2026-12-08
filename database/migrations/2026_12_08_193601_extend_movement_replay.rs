use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        ALTER TABLE movement_revisions ADD COLUMN input_portion_id BIGINT REFERENCES lot_portions(id) ON DELETE RESTRICT;
        ALTER TABLE movement_revisions ADD COLUMN root_command_id BIGINT REFERENCES production_commands(id) ON DELETE RESTRICT;
        ALTER TABLE movement_revisions ADD CONSTRAINT replay_input_and_root CHECK ((input_portion_id IS NULL) = (root_command_id IS NULL));
        CREATE INDEX movement_revisions_root ON movement_revisions(root_command_id);
        CREATE INDEX portion_consumptions_command ON portion_consumptions(command_id);
        CREATE INDEX lot_portions_command ON lot_portions(command_id);

        CREATE VIEW effective_movements AS
        SELECT m.id AS movement_id, p.lot_id, COALESCE(r.input_portion_id,p.id) AS input_portion_id,
            COALESCE(r.command_id,m.id) AS command_id, r.id AS revision_id, COALESCE(r.revision,0) AS revision,
            COALESCE(r.status,'corrected') AS status,
            CASE WHEN r.id IS NULL THEN (m.payload->'input'->>'destination_id')::bigint ELSE r.destination_id END AS destination_id,
            CASE WHEN r.id IS NULL THEN (m.payload->'input'->>'quantity')::numeric ELSE r.quantity END AS quantity,
            COALESCE(r.occurred_on,m.occurred_on) AS occurred_on
        FROM production_commands m JOIN portion_consumptions x ON x.command_id = m.id
        JOIN lot_portions p ON p.id = x.portion_id
        LEFT JOIN LATERAL (SELECT * FROM movement_revisions WHERE movement_id = m.id ORDER BY revision DESC LIMIT 1) r ON true
        WHERE m.kind = 'move';

        CREATE VIEW effective_portions AS
        SELECT p.*, c.occurred_on AS starts_on, m.revision_id AS origin_revision_id
        FROM lot_portions p JOIN production_commands c ON c.id = p.command_id
        LEFT JOIN effective_movements m ON m.command_id = p.command_id
        WHERE c.kind = 'receive' OR m.movement_id IS NOT NULL;

        CREATE VIEW effective_portion_stays AS
        SELECT p.*, m.occurred_on AS ends_on, m.command_id AS consumed_by, m.revision_id AS ending_revision_id
        FROM effective_portions p LEFT JOIN effective_movements m ON m.input_portion_id = p.id;

        CREATE OR REPLACE FUNCTION check_movement_correction() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE correction movement_revisions; original lot_portions; replaced BIGINT; output_count INTEGER;
        BEGIN
            IF NEW.kind <> 'correct_movement' OR NEW.receipt IS NULL THEN RETURN NEW; END IF;
            SELECT * INTO correction FROM movement_revisions WHERE command_id = NEW.id;
            IF NOT FOUND OR NOT EXISTS (SELECT 1 FROM production_commands WHERE id = correction.movement_id AND kind = 'move' AND sealed_at IS NOT NULL) THEN
                RAISE EXCEPTION 'A correction must identify a sealed movement' USING ERRCODE = '23514';
            END IF;
            IF correction.input_portion_id IS NULL THEN
                SELECT p.* INTO original FROM lot_portions p JOIN portion_consumptions c ON c.portion_id = p.id WHERE c.command_id = correction.movement_id;
            ELSE
                SELECT * INTO original FROM lot_portions WHERE id = correction.input_portion_id;
            END IF;
            IF NOT EXISTS (SELECT 1 FROM portion_consumptions x JOIN lot_portions p ON p.id = x.portion_id
                WHERE x.command_id = correction.movement_id AND p.lot_id = original.lot_id)
                OR correction.occurred_on <> NEW.occurred_on
                OR (correction.root_command_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM production_commands root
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
            INSERT INTO work_requests(movement_revision_id) VALUES (correction.id);
            RETURN NEW;
        END;
        $$;

        CREATE FUNCTION validate_lot_route(lot BIGINT) RETURNS VOID LANGUAGE plpgsql AS $$
        BEGIN
            IF EXISTS (SELECT 1 FROM effective_movements m
                LEFT JOIN effective_portions p ON p.id = m.input_portion_id
                LEFT JOIN chambers c ON c.id = p.chamber_id
                WHERE m.lot_id = lot AND (p.id IS NULL OR p.lot_id <> lot OR m.occurred_on < p.starts_on
                    OR c.kind = 'terminal' OR (m.status = 'corrected' AND (m.destination_id = p.chamber_id OR m.quantity > p.quantity))))
                OR EXISTS (SELECT input_portion_id FROM effective_movements WHERE lot_id = lot GROUP BY input_portion_id HAVING count(*) > 1) THEN
                RAISE EXCEPTION 'Effective movements require coherent, unique inputs and chronology' USING ERRCODE = '23514';
            END IF;
            IF EXISTS (SELECT 1 FROM effective_movements m JOIN lot_portions p ON p.command_id = m.command_id
                WHERE m.lot_id = lot AND (p.parent_id IS DISTINCT FROM m.input_portion_id OR p.id <= m.input_portion_id OR p.lot_id <> lot)) THEN
                RAISE EXCEPTION 'Effective provenance must remain acyclic and within the lot' USING ERRCODE = '23514';
            END IF;
            IF EXISTS (SELECT 1 FROM lot_portions p WHERE p.lot_id = lot AND
                (NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id = p.id)) IS DISTINCT FROM
                (EXISTS(SELECT 1 FROM effective_portion_stays s WHERE s.id = p.id AND s.ends_on IS NULL)))
                OR (SELECT initial_quantity FROM lots WHERE id = lot) IS DISTINCT FROM
                   (SELECT sum(quantity) FROM effective_portion_stays WHERE lot_id = lot AND ends_on IS NULL) THEN
                RAISE EXCEPTION 'Current leaves must exactly conserve the effective lot route' USING ERRCODE = '23514';
            END IF;
        END;
        $$;
        CREATE FUNCTION require_valid_lot_route() RETURNS TRIGGER LANGUAGE plpgsql AS $$
        DECLARE lot BIGINT;
        BEGIN
            SELECT lot_id INTO lot FROM lot_portions WHERE command_id = NEW.id LIMIT 1;
            IF lot IS NOT NULL THEN PERFORM validate_lot_route(lot); END IF;
            RETURN NULL;
        END;
        $$;
        CREATE CONSTRAINT TRIGGER production_route_complete AFTER INSERT OR UPDATE ON production_commands
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION require_valid_lot_route();
    "#).unprepared().await?;
    Ok(())
}
