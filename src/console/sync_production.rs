use laravel::console::{Console, command};

#[command("production:sync")]
async fn sync_production(console: &mut Console) -> laravel::Result<()> {
    let transferred = crate::actions::lot_intakes::sync_due().await?;
    let count = crate::actions::chamber_control::refresh_all().await?;
    console.line(format!(
        "Transferred {transferred} due intakes; synchronized {count} occupied chambers."
    ));
    Ok(())
}
