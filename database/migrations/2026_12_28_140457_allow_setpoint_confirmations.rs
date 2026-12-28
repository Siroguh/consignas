use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE production_commands DROP CONSTRAINT production_commands_kind_check,
         ADD CONSTRAINT production_commands_kind_check CHECK (kind IN ('receive','move','distribute','manual',
            'withdraw','confirm_setpoint','correct_movement','incident','incident_action','correct_lot',
            'correct_intake','register_history','history_knowledge'));",
    ).unprepared().await?;
    Ok(())
}
