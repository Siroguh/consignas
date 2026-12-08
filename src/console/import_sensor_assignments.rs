use std::path::PathBuf;

use laravel::console::{Console, command};

use crate::actions::sensor_imports::{self, AssignmentImport};

/// Import previous sensor assignments without replacing subsequent corrections.
#[command("sensors:import")]
async fn import_sensor_assignments(
    /// JSON export of the previous application's sensor assignments.
    file: PathBuf,
    /// Enrolled Home Assistant source ID in this application.
    source: i64,
    /// Existing audit actor responsible for this import.
    #[arg(long)]
    actor: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    let input: AssignmentImport = serde_json::from_slice(&tokio::fs::read(file).await?)?;
    let revisions = sensor_imports::import(source, actor, &input).await?;
    console.success(format!("{} sensor assignments imported.", revisions.len()));
    Ok(())
}
