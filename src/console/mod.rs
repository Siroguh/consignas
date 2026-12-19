mod api_tokens;
mod enroll_ingestion_source;
mod process_deviations;
mod sync_production;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("production:sync").every_minute();
    schedule
        .command("deviations:process --limit 100")
        .cron("2-59/5 * * * *");
}
