use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE lot_revisions ADD COLUMN initial_quantity numeric CHECK (
            initial_quantity > 0 AND initial_quantity < 'Infinity'::numeric AND initial_quantity=trunc(initial_quantity))",
        "CREATE OR REPLACE VIEW effective_lots AS
            SELECT l.id,COALESCE(r.code,l.code) AS code,COALESCE(r.created_on,l.created_on) AS created_on,
                l.unit,COALESCE(q.initial_quantity,l.initial_quantity) AS initial_quantity,l.command_id,
                r.id AS revision_id,COALESCE(r.revision,0) AS revision,COALESCE(q.command_id,l.command_id) AS root_command_id
            FROM lots l LEFT JOIN LATERAL (SELECT * FROM lot_revisions WHERE lot_id=l.id ORDER BY revision DESC LIMIT 1) r ON true
            LEFT JOIN LATERAL (SELECT initial_quantity,command_id FROM lot_revisions WHERE lot_id=l.id
                AND initial_quantity IS NOT NULL ORDER BY revision DESC LIMIT 1) q ON true",
        "CREATE OR REPLACE VIEW effective_portions AS
            SELECT p.id,p.lot_id,p.chamber_id,p.quantity,p.parent_id,p.command_id,
                CASE WHEN p.parent_id IS NULL THEN COALESCE(i.received_on,original.occurred_on) ELSE c.occurred_on END AS starts_on,
                m.revision_id AS origin_revision_id
            FROM lot_portions p JOIN production_commands c ON c.id=p.command_id
            JOIN effective_lots l ON l.id=p.lot_id JOIN production_commands original ON original.id=l.command_id
            LEFT JOIN effective_movements m ON m.command_id=p.command_id
            LEFT JOIN effective_lot_intakes i ON i.lot_id=p.lot_id
            WHERE p.command_id=l.root_command_id OR m.movement_id IS NOT NULL",
        "CREATE OR REPLACE FUNCTION check_lot_revision() RETURNS trigger LANGUAGE plpgsql AS $$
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
        END; $$",
        "CREATE OR REPLACE FUNCTION validate_lot_intake(lot bigint) RETURNS void LANGUAGE plpgsql AS $$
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
        END; $$",
        "CREATE OR REPLACE FUNCTION validate_lot_route(lot bigint) RETURNS void LANGUAGE plpgsql AS $$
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
        END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
