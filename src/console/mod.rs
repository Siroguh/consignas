mod api_tokens;
mod compact_readings;
mod enroll_ingestion_source;
mod import_sensor_assignments;
mod inspire;
mod process_deviations;
mod process_ingestion;
mod sync_production;
mod web_users;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    schedule.command("ingestion:process --limit 100").every_minute();
    schedule.command("production:sync").every_minute();
    schedule.command("deviations:process --limit 100").every_minute();
}
