use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("SELECT request_evaluation(id, 'epoch') FROM chambers WHERE code = 'villarroya-01-01-102'")
        .statement()
        .await?;
    Ok(())
}
