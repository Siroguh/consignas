use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE lot_intakes ALTER COLUMN destination_id DROP NOT NULL;
         ALTER TABLE lot_intake_revisions ALTER COLUMN destination_id DROP NOT NULL;
         ALTER TABLE production_commands DROP CONSTRAINT production_commands_kind_check,
             ADD CONSTRAINT production_commands_kind_check CHECK (kind IN ('receive','move','distribute','manual',
             'withdraw','correct_movement','incident','incident_action','correct_lot','correct_intake',
             'register_history','history_knowledge'));

         -- Follow only the remainder in 102. A later return to 102 is a separate stay.
         CREATE FUNCTION initial_stay(lot bigint) RETURNS TABLE(portion_id bigint, movement_id bigint,
             destination_id bigint, occurred_on date) LANGUAGE sql STABLE AS $$
             WITH RECURSIVE initial AS (
                 SELECT p.id,p.chamber_id FROM effective_portions p
                 WHERE p.lot_id=lot AND p.parent_id IS NULL
                 UNION ALL
                 SELECT child.id,child.chamber_id FROM initial i JOIN effective_portions child
                     ON child.parent_id=i.id AND child.chamber_id=i.chamber_id WHERE child.lot_id=lot
             ) SELECT i.id,m.movement_id,m.destination_id,m.occurred_on FROM initial i
                 LEFT JOIN effective_movements m ON m.input_portion_id=i.id AND m.lot_id=lot;
         $$;

         CREATE FUNCTION valid_initial_distribution(lot bigint) RETURNS boolean LANGUAGE sql STABLE AS $$
             SELECT NOT EXISTS(SELECT 1 FROM effective_lot_intakes i
                 JOIN LATERAL initial_stay(i.lot_id) s ON true JOIN chambers c ON c.id=s.destination_id
                 WHERE i.lot_id=lot AND i.destination_id IS NULL AND (s.occurred_on<i.due_on OR c.kind<>'chamber'));
         $$;

         CREATE OR REPLACE FUNCTION validate_lot_intake(lot bigint) RETURNS void LANGUAGE plpgsql AS $$
         DECLARE intake effective_lot_intakes; movement effective_movements;
         BEGIN
             SELECT * INTO intake FROM effective_lot_intakes WHERE lot_id=lot;
             IF NOT FOUND THEN RETURN; END IF;
             IF NOT EXISTS(SELECT 1 FROM chambers WHERE id=intake.chamber_id AND code='villarroya-01-01-102')
                 OR (intake.destination_id IS NOT NULL AND NOT EXISTS(
                     SELECT 1 FROM chambers WHERE id=intake.destination_id AND kind='chamber'))
                 OR intake.destination_id=intake.chamber_id
                 OR intake.received_on IS DISTINCT FROM (SELECT created_on FROM effective_lots WHERE id=lot) THEN
                 RAISE EXCEPTION 'Invalid intake origin or destination' USING ERRCODE='23514';
             END IF;
             SELECT m.* INTO movement FROM lot_intake_transfers t JOIN effective_movements m ON m.movement_id=t.command_id WHERE t.lot_id=lot;
             IF FOUND AND (intake.destination_id IS NULL OR movement.lot_id<>lot OR NOT EXISTS(SELECT 1 FROM effective_portions p
                     WHERE p.id=movement.input_portion_id AND p.lot_id=lot AND p.chamber_id=intake.chamber_id AND p.parent_id IS NULL)
                 OR (movement.status='corrected' AND (movement.occurred_on IS DISTINCT FROM intake.due_on
                     OR movement.destination_id IS DISTINCT FROM intake.destination_id
                     OR movement.quantity IS DISTINCT FROM (SELECT initial_quantity FROM effective_lots WHERE id=lot)))
                 OR (movement.status='cancelled' AND movement.occurred_on<>intake.received_on)) THEN
                 RAISE EXCEPTION 'Managed transfer must follow the full effective intake' USING ERRCODE='23514';
             END IF;
             IF NOT valid_initial_distribution(lot) THEN
                 RAISE EXCEPTION 'Invalid initial distribution' USING ERRCODE='23514';
             END IF;
             PERFORM validate_lot_route(lot);
         END; $$;

         CREATE OR REPLACE FUNCTION require_valid_lot_route() RETURNS trigger LANGUAGE plpgsql AS $$
         DECLARE lot bigint;
         BEGIN
             SELECT lot_id INTO lot FROM lot_portions WHERE command_id=NEW.id LIMIT 1;
             IF lot IS NOT NULL THEN
                 IF EXISTS(SELECT 1 FROM lot_intakes WHERE lot_id=lot AND destination_id IS NULL) THEN
                     PERFORM validate_lot_intake(lot);
                 ELSE
                     PERFORM validate_lot_route(lot);
                 END IF;
             END IF;
             RETURN NULL;
         END; $$;",
    ).unprepared().await?;
    Ok(())
}
