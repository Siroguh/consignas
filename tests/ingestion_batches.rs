use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

const ENDPOINT: &str = "/api/ingestion/batches";
const TOKEN: &str = "test-home-assistant-token-32-characters-minimum";
const SOURCE: i64 = 100_000;

fn configured() -> Application {
    app::testing::configure()
        .with_env("HA_INGEST_SOURCE_ID", SOURCE.to_string())
        .with_env("HA_INGEST_TOKEN_SHA256", hex::encode(Sha256::digest(TOKEN)))
        .create()
}

async fn catalogue() -> laravel::Result<()> {
    db::query!(
        "INSERT INTO sources (id, installation_key, name)
         VALUES ({SOURCE}, '00000000-0000-0000-0000-000000000001', 'Home Assistant')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO source_epochs (source_id, epoch_key, identity_contract)
         VALUES ({SOURCE}, 'installation-epoch', jsonb_build_object('version', 1))"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO sensors (source_id, entity_key, metric, name)
         VALUES ({SOURCE}, 'sensor.temperature', 'temperature', 'Temperature')"
    )
    .insert()
    .await?;
    Ok(())
}

fn report(key: &str) -> Value {
    json!({
        "entity_key": "sensor.temperature", "namespace": "ha-report-v1", "event_key": key,
        "state": "5.2", "unit": "°C", "timestamp": "2026-12-08T10:00:00.123456Z",
        "attributes": {"friendly_name": "Temperature"},
    })
}

fn batch(key: &str, items: Vec<Value>) -> Value {
    json!({
        "protocol_version": "1", "batch_key": key, "epoch_key": "installation-epoch",
        "lane": "live", "items": items,
    })
}

#[laravel::test(app = configured)]
async fn equal_reports_are_stored_and_retries_return_the_original_receipt(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let payload = batch("first", vec![report("a"), report("b")]);
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(payload.clone())
        .await
        .assert_ok()
        .assert_json(json!({
            "custody": true, "item_count": 2,
            "items": [{"ordinal": 0, "disposition": "new"}, {"ordinal": 1, "disposition": "new"}],
        }));
    let receipt: Value = db::query!("SELECT receipt FROM ingestion_batches")
        .scalar()
        .await?
        .unwrap();
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(payload)
        .await
        .assert_ok()
        .assert_exact_json(receipt);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    app.assert_database_count("ingestion_batches", 1).await;
    app.assert_database_count("readings", 2).await;
    app.assert_database_count("reading_variants", 2).await;
    app.assert_database_count("ingestion_work", 1).await;
    app.assert_database_has("ingestion_work", json!({"state": "pending", "attempts": 0}))
        .await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn resending_a_report_in_a_different_batch_does_not_duplicate_it(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("first", vec![report("a")]))
        .await
        .assert_ok();
    let mut history = batch("history", vec![report("a")]);
    history["lane"] = json!("history");
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(history)
        .await
        .assert_ok()
        .assert_json_path("items.0.disposition", "duplicate");
    app.assert_database_count("ingestion_batches", 2).await;
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("reading_variants", 1).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn conflicting_report_content_is_kept_without_overwriting_the_original(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("first", vec![report("a")]))
        .await
        .assert_ok();
    let mut changed = report("a");
    changed["state"] = json!("9.1");
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("second", vec![changed]))
        .await
        .assert_ok()
        .assert_json_path("items.0.disposition", "conflict");
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("reading_variants", 2).await;
    app.assert_database_has("reading_variants", json!({"raw_state": "5.2"}))
        .await;
    app.assert_database_has("reading_variants", json!({"raw_state": "9.1"}))
        .await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test(app = configured)]
async fn reusing_a_batch_key_returns_a_durable_conflict(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("same-key", vec![report("a")]))
        .await
        .assert_ok();
    for _ in 0..2 {
        app.post(ENDPOINT)
            .token(TOKEN)
            .json(batch("same-key", vec![report("b")]))
            .await
            .assert_status(409)
            .assert_json(json!({"error": "batch_key_reused", "custody": false}));
    }
    app.assert_database_count("ingestion_batches", 1).await;
    app.assert_database_count("ingestion_conflicts", 1).await;
    app.assert_database_count("readings", 1).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn malformed_items_are_quarantined_without_blocking_valid_reports(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let mut unknown = report("unknown");
    unknown["entity_key"] = json!("sensor.not_enrolled");
    let mut nul = report("nul");
    nul["state"] = json!("\u{0}");
    let payload = batch(
        "mixed",
        vec![json!({"unidentified": true}), unknown, nul, report("valid")],
    );
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(payload)
        .await
        .assert_ok()
        .assert_json(json!({
            "custody": true, "item_count": 4, "items": [
                {"disposition": "quarantined", "error": "invalid_report"},
                {"disposition": "quarantined", "error": "unknown_sensor"},
                {"disposition": "quarantined", "error": "invalid_report"},
                {"disposition": "new"},
            ],
        }));
    app.assert_database_count("ingestion_batch_items", 4).await;
    app.assert_database_count("readings", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test(app = configured)]
async fn original_bytes_empty_states_and_unparseable_timestamps_are_preserved(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let raw = r#"{ "protocol_version":"1", "batch_key":"raw", "epoch_key":"installation-epoch", "lane":"live", "items":[{"entity_key":"sensor.temperature","namespace":"ha-report-v1","event_key":"a","state":"","unit":"  °C  ","timestamp":"broken clock","attributes":{"note":"  unchanged  "}}]}"#;
    app.post(ENDPOINT)
        .token(TOKEN)
        .header("accept", "application/json")
        .header("content-type", "application/json")
        .body(raw)
        .await
        .assert_ok();
    let bytes = db::query!("SELECT payload FROM ingestion_batches")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(bytes, raw.as_bytes());
    let hash = db::query!("SELECT payload_sha256 FROM ingestion_batches")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(hash, Sha256::digest(raw).to_vec());
    let original: Value = serde_json::from_slice(
        &db::query!("SELECT raw_payload FROM reading_variants")
            .scalar::<Vec<u8>>()
            .await?
            .unwrap(),
    )?;
    assert_eq!(original["attributes"]["note"], "  unchanged  ");
    app.assert_database_has(
        "reading_variants",
        json!({
            "raw_state": "", "raw_unit": "  °C  ", "source_timestamp": "broken clock", "observed_at": null,
        }),
    )
    .await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_failed_enrollment_check_rolls_back_the_batch_and_pending_work(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let mut payload = batch("unknown-epoch", vec![report("a")]);
    payload["epoch_key"] = json!("not-enrolled");
    app.post(ENDPOINT).token(TOKEN).json(payload).await.assert_status(422);
    app.assert_database_count("ingestion_batches", 0).await;
    app.assert_database_count("ingestion_work", 0).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn only_the_configured_active_source_can_send_reports(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let payload = batch("auth", vec![report("a")]);
    app.post(ENDPOINT).json(payload.clone()).await.assert_status(401);
    app.post(ENDPOINT)
        .token("incorrect-token-with-sufficient-length")
        .json(payload.clone())
        .await
        .assert_status(401);
    db::query!("UPDATE sources SET archived_at = CURRENT_TIMESTAMP WHERE id = {SOURCE}")
        .update()
        .await?;
    app.post(ENDPOINT).token(TOKEN).json(payload).await.assert_status(401);
    app.assert_database_count("ingestion_batches", 0).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn another_sources_sensor_cannot_be_used_by_the_sender(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let other = db::query!(
        "INSERT INTO sources (installation_key, name)
         VALUES ('00000000-0000-0000-0000-000000000002', 'Other HA') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO sensors (source_id, entity_key, metric, name)
         VALUES ({other}, 'sensor.other_temperature', 'temperature', 'Other')"
    )
    .insert()
    .await?;
    let mut item = report("a");
    item["entity_key"] = json!("sensor.other_temperature");
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("cross-source", vec![item]))
        .await
        .assert_ok()
        .assert_json_path("items.0.error", "unknown_sensor");
    app.assert_database_count("readings", 0).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn invalid_envelopes_and_oversized_requests_receive_no_receipt(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let empty = batch("empty", vec![]);
    let too_many = batch("too-many", vec![report("a"); 501]);
    let mut wrong_version = batch("version", vec![report("a")]);
    wrong_version["protocol_version"] = json!("2");
    let mut impersonation = batch("impersonation", vec![report("a")]);
    impersonation["source_id"] = json!(123);
    for payload in [empty, too_many, wrong_version, impersonation] {
        app.post(ENDPOINT).token(TOKEN).json(payload).await.assert_status(422);
    }
    let mut huge = report("huge");
    huge["state"] = json!("x".repeat(1024 * 1024));
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("huge", vec![huge]))
        .await
        .assert_status(413);
    app.assert_database_count("ingestion_batches", 0).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn repeated_and_conflicting_items_in_one_batch_each_get_a_receipt(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let original = report("a");
    let mut changed = original.clone();
    changed["state"] = json!("7.9");
    let payload = batch(
        "within-batch",
        vec![original.clone(), original, changed.clone(), changed],
    );
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(payload)
        .await
        .assert_ok()
        .assert_json(json!({
            "item_count": 4, "items": [
                {"ordinal": 0, "disposition": "new"},
                {"ordinal": 1, "disposition": "duplicate"},
                {"ordinal": 2, "disposition": "conflict"},
                {"ordinal": 3, "disposition": "duplicate"},
            ],
        }));
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("reading_variants", 2).await;
    app.assert_database_count("ingestion_batch_items", 4).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_full_batch_preserves_every_report_and_its_original_order(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let items = (0..500).map(|ordinal| report(&format!("event-{ordinal}"))).collect();
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(batch("full", items))
        .await
        .assert_ok()
        .assert_json_path("item_count", 500)
        .assert_json_count_at("items", 500)
        .assert_json_path("items.499.ordinal", 499);
    app.assert_database_count("readings", 500).await;
    app.assert_database_count("reading_variants", 500).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    let mismatches = db::query!(
        "SELECT count(*) FROM ingestion_batch_items i JOIN readings r ON r.id = i.reading_id
         WHERE r.source_event_key <> 'event-' || i.ordinal::text"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(mismatches, Some(0));
    Ok(())
}

#[laravel::test(app = configured)]
async fn the_adapter_catalogue_is_authenticated_and_scoped_to_its_source(app: Application) -> laravel::Result<()> {
    catalogue().await?;
    let other = db::query!(
        "INSERT INTO sources (installation_key, name)
         VALUES ('00000000-0000-0000-0000-000000000002', 'Other HA') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO sensors (source_id, entity_key, metric, name)
         VALUES ({other}, 'sensor.private', 'temperature', 'Other sensor')"
    )
    .insert()
    .await?;
    app.get("/api/ingestion/source")
        .header("accept", "application/json")
        .await
        .assert_status(401);
    app.get("/api/ingestion/source")
        .token(TOKEN)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "protocol_version": "1", "source_id": SOURCE, "epochs": ["installation-epoch"],
            "sensors": [{"entity_key": "sensor.temperature", "metric": "temperature", "name": "Temperature"}],
            "max_batch_items": 500, "max_batch_bytes": 1_048_576,
        }));
    Ok(())
}
