use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE VIEW setpoint_stays AS
        WITH RECURSIVE events AS (
            SELECT h.chamber_id, h.command_id, h.effective_on, min(h.effective_at) AS instant
            FROM chamber_setpoint_history h
            WHERE h.cause IN ('lot_received','portion_arrived','portion_departed','portion_distributed','automatic_intake_transfer')
            GROUP BY h.chamber_id, h.command_id, h.effective_on
        ), moves AS (
            SELECT m.command_id, COALESCE((c.payload->>'distribution_id')::bigint,m.movement_id) AS original
            FROM effective_movements m JOIN production_commands c ON c.id=m.movement_id
        ), stays AS (
            SELECT p.id,p.parent_id,p.lot_id,p.chamber_id,p.quantity,p.starts_on,
                COALESCE(arrival.instant,p.starts_on::timestamp AT TIME ZONE 'Europe/Madrid') AS arrival,
                COALESCE(departure.instant,p.ends_on::timestamp AT TIME ZONE 'Europe/Madrid') AS departure
            FROM effective_portion_stays p JOIN lots l ON l.id=p.lot_id
            LEFT JOIN moves a ON a.command_id=p.command_id
            LEFT JOIN moves d ON d.command_id=p.consumed_by
            LEFT JOIN events arrival ON arrival.chamber_id=p.chamber_id AND arrival.effective_on=p.starts_on
                AND arrival.command_id=COALESCE(a.original,l.command_id)
            LEFT JOIN events departure ON departure.chamber_id=p.chamber_id AND departure.effective_on=p.ends_on
                AND departure.command_id=d.original
        ), route AS (
            SELECT s.*,s.arrival AS starts_at FROM stays s WHERE s.parent_id IS NULL
            UNION ALL
            SELECT s.*,greatest(s.arrival,parent.starts_at,parent.departure)
            FROM stays s JOIN route parent ON parent.id=s.parent_id
        )
        SELECT id,lot_id,chamber_id,quantity,starts_on,starts_at,
            CASE WHEN departure IS NOT NULL THEN greatest(starts_at,departure) END AS ends_at
        FROM route"
    ).unprepared().await?;
    Ok(())
}
