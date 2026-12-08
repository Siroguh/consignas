use std::path::PathBuf;

use laravel::console::{Console, command};

use crate::actions::ingestion_sources::{self, Enrollment};

/// Enroll a Home Assistant installation, identity epoch and sensor catalogue from JSON.
#[command("ingestion:enroll")]
async fn enroll_ingestion_source(
    /// JSON file containing installation_key, name, epoch_key and sensors.
    file: PathBuf,
    console: &mut Console,
) -> laravel::Result<()> {
    let input: Enrollment = serde_json::from_slice(&tokio::fs::read(file).await?)?;
    let source = ingestion_sources::enroll(&input).await?;
    console.success(format!("Source enrolled. Configure HA_INGEST_SOURCE_ID={source}"));
    Ok(())
}
