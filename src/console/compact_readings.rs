use laravel::console::{Console, command};

use crate::actions::reading_compaction;

/// Replace a source's raw sensor history with five-minute summaries; restartable.
#[command("readings:compact")]
async fn compact_readings(
    #[arg(long)] source: i64,
    #[arg(long, default_value_t = 20_000)] chunk: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    if !(1..=50_000).contains(&chunk) {
        return Err(laravel::abort(422));
    }
    reading_compaction::begin(source).await?;
    let mut pages = 0;
    while reading_compaction::aggregate_chunk(source, chunk).await? {
        pages += 1;
        if pages % 25 == 0 {
            console.line(format!("Aggregated {pages} chunks."));
        }
    }
    reading_compaction::prepare_pruning(source).await?;
    while reading_compaction::prune_chunk(source, chunk).await? {}
    console.line(reading_compaction::finish_pruning(source).await?.to_string());
    console.line("Reclaim deleted disk space with PostgreSQL VACUUM FULL while the application is stopped.");
    Ok(())
}
