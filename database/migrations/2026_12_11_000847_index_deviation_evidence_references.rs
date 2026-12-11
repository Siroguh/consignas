use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE INDEX IF NOT EXISTS deviation_references_variant ON deviation_run_references(variant_id) WHERE variant_id IS NOT NULL")
        .statement().await?;
    tx.query("CREATE INDEX IF NOT EXISTS deviation_references_observation ON deviation_run_references(observation_id) WHERE observation_id IS NOT NULL")
        .statement().await?;
    Ok(())
}
