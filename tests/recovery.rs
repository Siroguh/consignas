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
async fn frozen_pages_resume_after_compaction_and_pruned_receipts_remain_replayable(
    app: Application,
) -> laravel::Result<()> {
    use app::actions::reading_compaction;
    setup().await?;
    let mut first = page();
    first["cursor_after"] = json!({"timestamp":1779099479.4690819_f64,"state_id":42});
    app.post(PAGES).token(TOKEN).json(first.clone()).await.assert_ok();
    reading_compaction::begin(SOURCE).await?;
    while reading_compaction::aggregate_chunk(SOURCE, 10).await? {}
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 10).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    let replay = app.post(PAGES).token(TOKEN).json(first.clone()).await;
    replay
        .assert_ok()
        .assert_json_path("compacted", true)
        .assert_json_path("review_required", false);
    assert_eq!(replay.json()["cursor_after"], first["cursor_after"]);
    db::query!("SET CONSTRAINTS ALL DEFERRED").statement().await?;
    let mut next = first.clone();
    next["page_key"] = json!("page-1");
    next["sequence"] = json!(1);
    next["cursor_before"] = first["cursor_after"].clone();
    next["cursor_after"] = json!({"state_id":43});
    next["completed"] = json!(true);
    next["batch"]["batch_key"] = json!("batch-1");
    next["batch"]["items"][0]["event_key"] = json!("row-43");
    let response = app.post(PAGES).token(TOKEN).json(next.clone()).await;
    response
        .assert_ok()
        .assert_json_path("window_backfill", true)
        .assert_json_path("compacted", true)
        .assert_json_path("review_required", false);
    app.assert_database_count("readings", 0).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("ingestion_batch_items", 0).await;
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM recovery_receipts WHERE convert_from(payload,'UTF8')::jsonb->'batch' IS NOT NULL"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    app.post(PAGES)
        .token(TOKEN)
        .json(next.clone())
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    app.assert_database_has("sensor_reading_windows", json!({"sample_count":2,"value_sum":"10"}))
        .await;
    next["batch"]["items"][0]["state"] = json!("7");
    app.post(PAGES).token(TOKEN).json(next).await.assert_status(409);
    assert_eq!(
        db::query!("SELECT payload FROM recovery_conflicts")
            .scalar::<Vec<u8>>()
            .await?,
        Some(b"{}".to_vec())
    );
    Ok(())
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
async fn recorder_cursors_keep_the_exact_timestamp_through_custody_and_retries(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    let mut input = page();
    input["cursor_after"] = json!({"timestamp":1779099479.4690819_f64,"state_id":12941324});
    let response = app.post(PAGES).token(TOKEN).json(input.clone()).await;
    response.assert_ok();
    assert_eq!(
        response.json()["cursor_after"]["timestamp"].as_f64(),
        Some(1779099479.4690819_f64)
    );
    app.post(PAGES)
        .token(TOKEN)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    input["page_key"] = json!("page-1");
    input["sequence"] = json!(1);
    input["cursor_before"] = input["cursor_after"].clone();
    input["batch"] = Value::Null;
    input["completed"] = json!(true);
    app.post(PAGES).token(TOKEN).json(input).await.assert_ok();
    app.assert_database_count("history_pages", 2).await;
    Ok(())
}

#[laravel::test(app = configured)]
async fn historical_retries_recover_legacy_rounded_cursors_from_the_original_payload(
    app: Application,
) -> laravel::Result<()> {
    setup().await?;
    let mut input = page();
    input["cursor_after"] = json!({"timestamp":1779099479.4690819_f64,"state_id":12941324});
    input["batch"] = Value::Null;
    let payload = serde_json::to_vec(&input)?;
    let hash = Sha256::digest(&payload).to_vec();
    let rounded = json!({"timestamp":1779099479.469082_f64,"state_id":12941324});
    let epoch = db::query!("SELECT id FROM source_epochs WHERE source_id = {SOURCE}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let import = db::query!("INSERT INTO history_imports(source_id,source_epoch_id,sensor_id,requested_from,requested_to,import_key)
        SELECT {SOURCE},{epoch},id,'2026-12-01T00:00:00Z','2026-12-02T00:00:00Z','import-1' FROM sensors WHERE source_id = {SOURCE} RETURNING id")
        .insert_returning_id().await?.unwrap();
    let id = db::query!("INSERT INTO history_pages(import_id,source_id,page_key,sequence,cursor_before,cursor_after,queried_at,result_count,coverage_note)
        VALUES ({import},{SOURCE},'page-0',0,'null'::jsonb,{rounded},'2026-12-08T10:00:00Z',0,'Recorder') RETURNING id")
        .insert_returning_id().await?.unwrap();
    let now = laravel::now();
    db::query!("UPDATE history_pages SET sealed_at = {now} WHERE id = {id}")
        .update()
        .await?;
    let receipt = json!({"protocol_version":"1","source_id":SOURCE,"epoch_key":"epoch","kind":"history_page",
        "delivery_key":"page-0","custody":true,"payload_sha256":hex::encode(&hash),"import_id":import,
        "page_id":id,"sequence":0,"cursor_after":rounded,"completed":false,"batch":null});
    db::query!("INSERT INTO recovery_receipts(source_id,source_epoch_id,kind,delivery_key,payload,payload_sha256,receipt,page_id,received_at)
        VALUES ({SOURCE},{epoch},'history_page','page-0',{payload},{hash},{receipt},{id},{now})").insert().await?;
    let response = app.post(PAGES).token(TOKEN).json(input.clone()).await;
    response.assert_ok();
    assert_eq!(
        response.json()["cursor_after"]["timestamp"].as_f64(),
        Some(1779099479.4690819_f64)
    );
    input["page_key"] = json!("page-1");
    input["sequence"] = json!(1);
    input["cursor_before"] = input["cursor_after"].clone();
    input["completed"] = json!(true);
    app.post(PAGES).token(TOKEN).json(input).await.assert_ok();
    assert_eq!(
        db::query!("SELECT receipt FROM recovery_receipts WHERE page_id = {id}")
            .scalar::<Value>()
            .await?,
        Some(receipt)
    );
    assert_eq!(
        db::query!("SELECT payload FROM recovery_receipts WHERE page_id = {id}")
            .scalar::<Vec<u8>>()
            .await?,
        Some(payload)
    );
    app.assert_database_count("history_pages", 2).await;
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
