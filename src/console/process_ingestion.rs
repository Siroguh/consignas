use laravel::console::{Console, command};

use crate::actions::ingestion_processing;

/// Interpret pending sensor reports, recovering expired processing leases.
#[command("ingestion:process")]
async fn process_ingestion(
    /// Maximum batches to claim in this invocation.
    #[arg(long, default_value_t = 100)]
    limit: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    let processed = ingestion_processing::run(limit).await?;
    console.line(format!("Processed {processed} batches."));
    Ok(())
}
