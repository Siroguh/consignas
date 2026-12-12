use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE ingestion_work w SET state='completed',completed_at=s.completed_at,
        leased_until=NULL,last_error=NULL
        FROM ingestion_batches b JOIN source_reading_storage s ON s.source_id=b.source_id
        WHERE w.batch_id=b.id AND s.mode='five_minute' AND s.completed_at IS NOT NULL
        AND w.state IN ('pending','running','retry')
        AND NOT COALESCE((b.receipt->>'window_backfill')::boolean,false)
        AND NOT EXISTS(SELECT 1 FROM ingestion_batch_items i WHERE i.batch_id=b.id
            AND i.disposition IN ('conflict','quarantined'))")
        .unprepared().await?;
    Ok(())
}
