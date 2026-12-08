use laravel::console::{Console, command};

/// Evaluate production conditions and revise automatic incidents from retained evidence.
#[command("deviations:process")]
async fn process_deviations(
    #[arg(long, default_value_t = 100)] limit: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    let count = crate::actions::deviation_processing::run(limit).await?;
    console.line(format!("Evaluated {count} chambers."));
    Ok(())
}
