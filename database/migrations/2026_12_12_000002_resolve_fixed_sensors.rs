use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        CREATE VIEW effective_sensor_locations AS
        SELECT i.id,i.revision_id,i.chamber_id,i.position,i.certainty,i.evidence_note,i.ends_at,
            CASE WHEN i.ends_at IS NULL AND i.certainty <> 'uncertain'
                AND NOT EXISTS (SELECT 1 FROM sensor_mapping_intervals other
                    WHERE other.revision_id=i.revision_id AND other.id<>i.id)
                THEN NULL ELSE i.starts_at END AS starts_at
        FROM sensor_mapping_intervals i;
        UPDATE deviation_generation SET generation=generation+1 WHERE id=1;
    "#).unprepared().await?;
    Ok(())
}
