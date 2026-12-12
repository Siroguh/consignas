use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

const TOKEN: &str = "test-home-assistant-recovery-token-at-least-32-characters";
const SOURCE: i64 = 120_000;
const EVENTS: &str = "/api/ingestion/capture-events";

fn configured() -> Application {
    app::testing::configure()
        .with_env("HA_INGEST_SOURCE_ID", SOURCE.to_string())
        .with_env("HA_INGEST_TOKEN_SHA256", hex::encode(Sha256::digest(TOKEN)))
        .create()
}

async fn setup() -> laravel::Result<()> {
    db::query!(
        "INSERT INTO sources(id,installation_key,name) VALUES ({SOURCE},'00000000-0000-4000-8000-000000000042','HA')"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO source_epochs(source_id,epoch_key) VALUES ({SOURCE},'epoch')")
        .insert()
        .await?;
    db::query!(
        "INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({SOURCE},'sensor.temperature','temperature','T')"
    )
    .insert()
    .await?;
    Ok(())
}
#[laravel::test(app = configured)]
async fn capture_events_preserve_gaps_and_authenticate_without_fabricating_readings(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    let event = json!({"protocol_version":"1","epoch_key":"epoch","event_key":"gap-1","kind":"history_limitation",
        "reported_at":"2026-12-08T10:00:00Z","details":{"local_kind":"capture_gap","reports":3}});
    app.post(EVENTS).json(event.clone()).await.assert_status(401);

    let response = app.post(EVENTS).token(TOKEN).json(event.clone()).await;
    response.assert_ok().assert_json_path("custody", true);
    app.post(EVENTS)
        .token(TOKEN)
        .json(event.clone())
        .await
        .assert_exact_json(response.json());
    let mut changed = event.clone();
    changed["details"]["reports"] = json!(4);
    app.post(EVENTS).token(TOKEN).json(changed).await.assert_status(409);
    let mut other = event.clone();
    other["event_key"] = json!("other");
    other["entity_key"] = json!("sensor.elsewhere");
    app.post(EVENTS).token(TOKEN).json(other).await.assert_status(422);
    let mut bad = event;
    bad["kind"] = json!("made_up");
    app.post(EVENTS).token(TOKEN).json(bad).await.assert_status(422);
    app.assert_database_count("capture_events", 1).await;
    app.assert_database_count("sensor_reading_windows", 0).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}
