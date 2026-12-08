use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(r#"
        ALTER TABLE lots ADD CONSTRAINT lots_piece_unit CHECK(unit = 'pieces');
        ALTER TABLE lots ADD CONSTRAINT lots_whole_pieces CHECK(initial_quantity = trunc(initial_quantity));
        ALTER TABLE lot_portions ADD CONSTRAINT portions_whole_pieces CHECK(quantity = trunc(quantity));
        ALTER TABLE movement_revisions ADD CONSTRAINT movements_whole_pieces CHECK(quantity = trunc(quantity));
    "#).unprepared().await?;
    Ok(())
}
