use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE users
        ADD COLUMN actor_id BIGINT REFERENCES actors(id) ON DELETE RESTRICT,
        ADD COLUMN can_write_catalogue BOOLEAN NOT NULL DEFAULT FALSE,
        ADD COLUMN can_write_plans BOOLEAN NOT NULL DEFAULT FALSE,
        ADD COLUMN can_write_production BOOLEAN NOT NULL DEFAULT FALSE")
        .unprepared().await?;
    Ok(())
}
