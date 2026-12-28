use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE VIEW setpoint_stays AS
        WITH events AS (
            SELECT h.chamber_id, h.command_id, h.effective_on, min(h.effective_at) AS instant
            FROM chamber_setpoint_history h
            WHERE h.cause IN ('lot_received','portion_arrived','portion_departed','portion_distributed','automatic_intake_transfer')
            GROUP BY h.chamber_id, h.command_id, h.effective_on
        ), moves AS (
            SELECT m.command_id, COALESCE((c.payload->>'distribution_id')::bigint,m.movement_id) AS original
            FROM effective_movements m JOIN production_commands c ON c.id=m.movement_id
        )
        SELECT p.id,p.lot_id,p.chamber_id,p.quantity,p.starts_on,
            COALESCE(arrival.instant,p.starts_on::timestamp AT TIME ZONE 'Europe/Madrid') AS starts_at,
            COALESCE(departure.instant,p.ends_on::timestamp AT TIME ZONE 'Europe/Madrid') AS ends_at
        FROM effective_portion_stays p JOIN lots l ON l.id=p.lot_id
        LEFT JOIN moves a ON a.command_id=p.command_id
        LEFT JOIN moves d ON d.command_id=p.consumed_by
        LEFT JOIN events arrival ON arrival.chamber_id=p.chamber_id AND arrival.effective_on=p.starts_on
            AND arrival.command_id=COALESCE(a.original,l.command_id)
        LEFT JOIN events departure ON departure.chamber_id=p.chamber_id AND departure.effective_on=p.ends_on
            AND departure.command_id=d.original"
    ).unprepared().await?;
    Ok(())
}
