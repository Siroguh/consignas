use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("INSERT INTO actors(id, kind, label) VALUES (-1, 'system', 'Sin atribución')")
        .statement()
        .await?;
    Ok(())
}
