use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("DELETE FROM api_tokens WHERE terminal_email IS NOT NULL").statement().await?;
    tx.query("ALTER TABLE api_tokens DROP COLUMN terminal_email").statement().await?;
    Ok(())
}
