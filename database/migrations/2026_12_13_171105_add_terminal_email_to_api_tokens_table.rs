use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_tokens", |table| {
            table.string("terminal_email").nullable();
        })
        .await?;
    tx.query("CREATE UNIQUE INDEX terminal_operators ON api_tokens (terminal_email) WHERE revoked_at IS NULL AND terminal_email IS NOT NULL")
        .statement()
        .await?;
    Ok(())
}
