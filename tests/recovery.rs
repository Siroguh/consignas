use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const TOKEN: &str = "test-home-assistant-recovery-token-at-least-32-characters";
const SOURCE: i64 = 120_000;
const PAGES: &str = "/api/ingestion/history-pages";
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
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES ({SOURCE},'epoch','{{}}'::jsonb)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({SOURCE},'sensor.temperature','temperature','T')"
    )
    .insert()
    .await?;
    Ok(())
}

fn page() -> Value {
    json!({"protocol_version":"1","epoch_key":"epoch","page_key":"page-0","import_key":"import-1","entity_key":"sensor.temperature",
        "requested_from":"2026-12-01T00:00:00Z","requested_to":"2026-12-02T00:00:00Z","sequence":0,
        "cursor_before":null,"cursor_after":{"state_id":42},"queried_at":"2026-12-08T10:00:00Z",
        "coverage_note":"Recorder retained state changes only; not complete report coverage","completed":false,
        "batch":{"protocol_version":"1","epoch_key":"epoch","batch_key":"batch-0","lane":"history","items":[
            {"entity_key":"sensor.temperature","namespace":"ha-recorder-v1","event_key":"row-42","state":"5","unit":"°C","timestamp":"2026-12-01T10:00:00Z"}]}})
}

#[laravel::test(app = configured)]
async fn pages_publish_custody_and_contiguous_checkpoints_atomically_and_retry_exactly(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    let response = app.post(PAGES).token(TOKEN).json(page()).await;
    response
        .assert_ok()
        .assert_json_path("custody", true)
        .assert_json_path("batch.items.0.disposition", "new");
    app.post(PAGES)
        .token(TOKEN)
        .json(page())
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    let mut next = page();
    next["page_key"] = json!("page-1");
    next["sequence"] = json!(1);
    next["cursor_before"] = next["cursor_after"].clone();
    next["batch"] = Value::Null;
    next["completed"] = json!(true);
    app.post(PAGES)
        .token(TOKEN)
        .json(next.clone())
        .await
        .assert_ok()
        .assert_json_path("completed", true);
    next["page_key"] = json!("page-2");
    next["sequence"] = json!(2);
    app.post(PAGES).token(TOKEN).json(next).await.assert_status(409);
    app.assert_database_count("history_imports", 1).await;
    app.assert_database_count("history_pages", 2).await;
    app.assert_database_count("readings", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test(app = configured)]
async fn skipped_or_mismatched_cursors_and_cross_sensor_batches_never_advance_the_checkpoint(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    let mut bad = page();
    bad["sequence"] = json!(1);
    app.post(PAGES).token(TOKEN).json(bad).await.assert_status(409);
    let mut bad = page();
    bad["batch"]["items"][0]["entity_key"] = json!("sensor.other");
    app.post(PAGES).token(TOKEN).json(bad).await.assert_status(422);
    app.assert_database_count("history_imports", 0).await;
    app.assert_database_count("ingestion_batches", 0).await;
    app.post(PAGES).token(TOKEN).json(page()).await.assert_ok();
    let mut bad = page();
    bad["page_key"] = json!("bad-next");
    bad["sequence"] = json!(1);
    app.post(PAGES).token(TOKEN).json(bad).await.assert_status(409);
    app.assert_database_count("history_pages", 1).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn conflicting_page_bytes_are_preserved_without_changing_original_custody(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    app.post(PAGES).token(TOKEN).json(page()).await.assert_ok();
    let mut changed = page();
    changed["coverage_note"] = json!("different claim");
    for _ in 0..2 {
        app.post(PAGES)
            .token(TOKEN)
            .json(changed.clone())
            .await
            .assert_status(409)
            .assert_json_path("custody", false);
    }
    app.assert_database_count("recovery_conflicts", 1).await;
    app.assert_database_count("history_pages", 1).await;
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE recovery_receipts SET payload = ''::bytea")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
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
    app.post(PAGES).json(page()).await.assert_status(401);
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
    app.assert_database_count("readings", 0).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}
