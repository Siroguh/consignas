use laravel::console::{Console, command};

#[command("production:sync")]
async fn sync_production(console: &mut Console) -> laravel::Result<()> {
    let count = crate::actions::chamber_control::refresh_all().await?;
    console.line(format!("Synchronized {count} occupied chambers."));
    Ok(())
}
