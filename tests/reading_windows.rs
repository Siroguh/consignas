use app::actions::{
    api_tokens, ingestion, ingestion_processing, observation_versions, reading_compaction, reading_windows,
};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::{db, str};
use serde_json::Value;
use sha2::{Digest, Sha256};

const SOURCE: i64 = 200_000;
const TOKEN: &str = "five-minute-ingestion-test-token-at-least-32";
const ENDPOINT: &str = "/api/ingestion/reading-windows";

fn configured() -> Application {
    app::testing::configure()
        .with_env("HA_INGEST_SOURCE_ID", SOURCE.to_string())
        .with_env("HA_INGEST_TOKEN_SHA256", hex::encode(Sha256::digest(TOKEN)))
        .create()
}

async fn setup(app: &Application) -> laravel::Result<(i64, i64, String)> {
    app.travel_to("2026-12-10T12:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let key = str::uuid();
    db::query!("INSERT INTO sources(id,installation_key,name) VALUES ({SOURCE},{key},'Window source')")
        .insert()
        .await?;
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES ({SOURCE},'epoch','{{}}'::jsonb)"
    )
    .insert()
    .await?;
    let sensor=db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({SOURCE},'sensor.temperature','temperature','Temperature') RETURNING id")
        .insert_returning_id().await?.unwrap();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Window reviewer') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Window reader", false, false, false, 30).await?;
    Ok((sensor, actor, token))
}

fn window() -> Value {
    json!({"entity_key":"sensor.temperature","starts_at":"2026-12-10T10:00:00Z",
        "sample_count":3,"numeric_count":3,"value_sum":"12","minimum":"1","maximum":"8",
        "first_observed_at":"2026-12-10T10:00:30Z","last_observed_at":"2026-12-10T10:04:59.999999Z","unit":"°C"})
}

#[laravel::test(app = configured)]
async fn recorder_snapshot_queued_during_compaction_can_complete_a_partial_legacy_window(
    app: Application,
) -> laravel::Result<()> {
    setup(&app).await?;
    legacy(vec![raw("partial", "1", "2026-12-10T10:00:30Z")]).await?;
    activate().await?;
    let payload = delivery(vec![window()]);
    app.post(ENDPOINT).token(TOKEN).json(payload.clone()).await.assert_ok();
    app.post(ENDPOINT).token(TOKEN).json(payload).await.assert_ok();
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"value_sum":"12","origin":"summary_5m_v1"}),
    )
    .await;
    app.assert_database_count("sensor_reading_windows", 1).await;
    Ok(())
}

fn delivery(windows: Vec<Value>) -> Value {
    json!({"protocol_version":reading_windows::POLICY,"epoch_key":"epoch","lane":"history","generated_at":"2026-12-10T11:00:00Z","windows":windows})
}

async fn activate() -> laravel::Result<()> {
    reading_compaction::begin(SOURCE).await?;
    while reading_compaction::aggregate_chunk(SOURCE, 2).await? {}
    Ok(())
}

#[laravel::test(app=configured)]
async fn window_delivery_is_authenticated_compact_and_idempotent(app: Application) -> laravel::Result<()> {
    let (sensor, _, token) = setup(&app).await?;
    activate().await?;
    let payload = delivery(vec![window()]);
    app.post(ENDPOINT).json(payload.clone()).await.assert_status(401);
    for _ in 0..2 {
        app.post(ENDPOINT)
            .token(TOKEN)
            .json(payload.clone())
            .await
            .assert_ok()
            .assert_json(json!({"stored":true,"window_count":1,"protocol_version":reading_windows::POLICY}));
    }
    app.assert_database_count("sensor_reading_windows", 1).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("ingestion_batches", 0).await;
    app.assert_database_count("observation_versions", 0).await;
    let response = app
        .get(format!(
            "/api/sensors/{sensor}/reading-windows?from=2026-12-10T10:00:00Z&to=2026-12-10T10:10:00Z"
        ))
        .token(&token)
        .await;
    response.assert_ok().assert_json_path("interval_seconds", 300);
    let value = response.json();
    let data = &value["data"][0];
    assert_eq!(data["sample_count"], 3);
    assert_eq!(data["minimum"], "1");
    assert_eq!(data["maximum"], "8");
    assert_eq!(
        data["mean"].as_str().unwrap().parse::<laravel::numeric::Decimal>()?,
        4.into()
    );
    assert_eq!(data["revision"], 1);
    Ok(())
}

#[laravel::test(app=configured)]
async fn invalid_windows_are_atomic_and_never_accepted_as_zero(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    activate().await?;
    for (field, value) in [
        ("starts_at", json!("2026-12-10T10:01:00Z")),
        ("sample_count", json!(0)),
        ("numeric_count", json!(4)),
        ("value_sum", json!("NaN")),
        ("minimum", json!("9")),
        ("unit", json!("F")),
        ("entity_key", json!("sensor.other")),
        ("last_observed_at", json!("2026-12-10T10:05:00Z")),
    ] {
        let mut bad = window();
        bad[field] = value;
        app.post(ENDPOINT)
            .token(TOKEN)
            .json(delivery(vec![bad]))
            .await
            .assert_status(422);
    }
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window(), window()]))
        .await
        .assert_status(422);
    app.assert_database_count("sensor_reading_windows", 0).await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn newer_complete_windows_replace_rather_than_accumulate_and_stale_retries_do_not_regress(
    app: Application,
) -> laravel::Result<()> {
    setup(&app).await?;
    activate().await?;
    let original = delivery(vec![window()]);
    app.post(ENDPOINT).token(TOKEN).json(original.clone()).await.assert_ok();
    let mut newer = original.clone();
    newer["generated_at"] = json!("2026-12-10T11:05:00Z");
    newer["windows"][0]["value_sum"] = json!("15");
    app.post(ENDPOINT).token(TOKEN).json(newer.clone()).await.assert_ok();
    app.post(ENDPOINT).token(TOKEN).json(original.clone()).await.assert_ok();
    let mut unchanged = newer.clone();
    unchanged["generated_at"] = json!("2026-12-10T11:10:00Z");
    app.post(ENDPOINT).token(TOKEN).json(unchanged).await.assert_ok();
    let mut stale = original;
    stale["generated_at"] = json!("2026-12-10T11:07:00Z");
    app.post(ENDPOINT).token(TOKEN).json(stale).await.assert_ok();
    newer["windows"][0]["value_sum"] = json!("18");
    newer["generated_at"] = json!("2026-12-10T11:10:00Z");
    app.post(ENDPOINT).token(TOKEN).json(newer).await.assert_status(409);
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"value_sum":"15","revision":2}),
    )
    .await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn coverage_keeps_empty_invalid_and_boundary_windows_distinct(app: Application) -> laravel::Result<()> {
    let (sensor, _, token) = setup(&app).await?;
    activate().await?;
    let mut invalid = window();
    invalid["starts_at"] = json!("2026-12-10T10:10:00Z");
    invalid["first_observed_at"] = json!("2026-12-10T10:10:30Z");
    invalid["last_observed_at"] = json!("2026-12-10T10:14:00Z");
    invalid["numeric_count"] = json!(0);
    invalid["value_sum"] = json!("0");
    invalid["minimum"] = Value::Null;
    invalid["maximum"] = Value::Null;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window(), invalid]))
        .await
        .assert_ok();
    let response = app
        .get(format!(
            "/api/sensors/{sensor}/coverage?from=2026-12-10T10:00:00Z&to=2026-12-10T10:15:00Z"
        ))
        .token(&token)
        .await;
    response.assert_ok();
    let body = response.json();
    assert_eq!(body["intervals"][0]["state"], "covered");
    assert_eq!(body["intervals"][0]["summary"]["sample_count"], 3);
    assert_eq!(body["intervals"][1]["reason"], "no_readings_in_window");
    assert_eq!(body["intervals"][2]["reason"], "invalid_readings_in_window");
    assert!(body["intervals"][2]["numeric_value"].is_null());
    assert_eq!(body["covered_microseconds"], 300_000_000i64);
    app.get(format!(
        "/api/sensors/{sensor}/coverage?from=2026-12-10T10:01:00Z&to=2026-12-10T10:05:00Z"
    ))
    .token(&token)
    .await
    .assert_ok()
    .assert_json_path("intervals.0.reason", "partial_aggregate_window");
    Ok(())
}

async fn legacy(items: Vec<Value>) -> laravel::Result<()> {
    ingestion::receive(
        SOURCE,
        &serde_json::to_vec(
            &json!({"protocol_version":"1","batch_key":str::uuid(),"epoch_key":"epoch",
        "lane":"history","items":items}),
        )?,
    )
    .await?;
    Ok(())
}

fn raw(key: &str, value: &str, at: &str) -> Value {
    json!({"entity_key":"sensor.temperature","namespace":"ha-recorder-v1","event_key":key,
        "state":value,"unit":"°C","timestamp":at,"attributes":{"original":"retire this bulky payload"}})
}

#[laravel::test(app = configured)]
async fn live_and_recorder_windows_never_add_the_same_interval_twice(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    let mut live = raw("live", "2", "2026-12-10T10:01:00Z");
    live["namespace"] = json!("ha-report-v1");
    legacy(vec![raw("history", "2", "2026-12-10T10:01:00Z"), live]).await?;
    activate().await?;
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":1,"value_sum":"2","lane":"live"}),
    )
    .await;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window()]))
        .await
        .assert_ok();
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":1,"value_sum":"2","lane":"live"}),
    )
    .await;
    let mut newer = delivery(vec![window()]);
    newer["lane"] = json!("live");
    newer["generated_at"] = json!("2026-12-10T12:00:00Z");
    app.travel(1.minutes());
    newer["generated_at"] = json!("2026-12-10T12:01:00Z");
    app.post(ENDPOINT).token(TOKEN).json(newer).await.assert_ok();
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"value_sum":"12","lane":"live"}),
    )
    .await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn historical_conversion_resumes_across_chunks_then_removes_raw_copies(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    legacy(vec![
        raw("one", "1", "2026-12-10T10:00:00Z"),
        raw("two", "3", "2026-12-10T10:02:00Z"),
        raw("three", "8", "2026-12-10T10:04:59.999999Z"),
        raw("boundary", "100", "2026-12-10T10:05:00Z"),
    ])
    .await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::begin(SOURCE).await?;
    assert!(reading_compaction::aggregate_chunk(SOURCE, 1).await?);
    let paused = ingestion::receive(
        SOURCE,
        &serde_json::to_vec(&json!({"protocol_version":"1",
        "batch_key":"paused","epoch_key":"epoch","lane":"history",
        "items":[raw("new","2","2026-12-10T10:10:00Z")]}))?,
    )
    .await
    .err()
    .unwrap();
    assert_eq!(paused.status().as_u16(), 503);
    reading_compaction::begin(SOURCE).await?;
    while reading_compaction::aggregate_chunk(SOURCE, 1).await? {}
    assert!(!reading_compaction::aggregate_chunk(SOURCE, 1).await?);
    app.assert_database_count("sensor_reading_windows", 2).await;
    let values = db::query!("SELECT mean::text FROM sensor_reading_window_values ORDER BY starts_at")
        .select_as::<String>()
        .await?;
    assert_eq!(
        values
            .iter()
            .map(|x| x.parse::<laravel::numeric::Decimal>().unwrap())
            .collect::<Vec<_>>(),
        vec![4.into(), 100.into()]
    );
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 2).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    app.assert_database_count("readings", 0).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("ingestion_batch_items", 0).await;
    let payload = db::query!("SELECT payload FROM ingestion_batches WHERE source_id={SOURCE}")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(payload, b"{}");
    reading_compaction::prepare_pruning(SOURCE).await?;
    assert!(!reading_compaction::prune_chunk(SOURCE, 2).await?);
    reading_compaction::finish_pruning(SOURCE).await?;
    Ok(())
}

#[laravel::test(app=configured)]
async fn pruning_stops_before_removing_evidence_if_the_summary_is_incomplete(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    legacy(vec![
        raw("one", "3", "2026-12-10T10:00:00Z"),
        raw("two", "3", "2026-12-10T10:02:00Z"),
    ])
    .await?;
    activate().await?;
    db::query!("UPDATE sensor_reading_windows SET sample_count=1,numeric_count=1,value_sum=3")
        .update()
        .await?;
    let error = reading_compaction::prepare_pruning(SOURCE).await.unwrap_err();
    assert_eq!(error.status().as_u16(), 409);
    assert!(reading_compaction::prune_chunk(SOURCE, 10).await.is_err());
    app.assert_database_count("reading_variants", 2).await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn pruning_keeps_the_review_flag_after_removing_quarantined_reports(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    let payload = serde_json::to_vec(
        &json!({"protocol_version":"1","batch_key":"partial","epoch_key":"epoch",
        "lane":"history","items":[raw("one","1","2026-12-10T10:01:00Z"),{"malformed":true}]}),
    )?;
    ingestion::receive(SOURCE, &payload).await?;
    activate().await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    db::query!("SET CONSTRAINTS ALL DEFERRED").statement().await?;
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 10).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    let replay = ingestion::receive(SOURCE, &payload).await?;
    assert_eq!(replay.body["review_required"], true);
    app.assert_database_count("ingestion_batch_items", 0).await;
    app.assert_database_has("ingestion_work", json!({"state":"blocked"}))
        .await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn invalid_backlog_items_require_review_without_saving_payloads_or_inventing_values(
    app: Application,
) -> laravel::Result<()> {
    setup(&app).await?;
    activate().await?;
    let payload = serde_json::to_vec(
        &json!({"protocol_version":"1","batch_key":"partial","epoch_key":"epoch",
        "lane":"history","items":[raw("one","unknown","2026-12-10T10:01:00Z"),raw("bad","4","unknown"),json!({"malformed":true})]}),
    )?;
    let receipt = ingestion::receive(SOURCE, &payload).await?;
    assert_eq!(receipt.body["review_required"], true);
    assert_eq!(ingestion::receive(SOURCE, &payload).await?.body, receipt.body);
    app.assert_database_count("ingestion_batch_items", 0).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_has("sensor_reading_windows", json!({"sample_count":1,"numeric_count":0}))
        .await;
    assert_eq!(
        db::query!("SELECT payload FROM ingestion_batches")
            .scalar::<Vec<u8>>()
            .await?,
        Some(b"{}".to_vec())
    );
    Ok(())
}

#[laravel::test(app=configured)]
async fn frozen_backlog_extends_compacted_prefix_once_and_survives_pruning(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    let original = serde_json::to_vec(
        &json!({"protocol_version":"1","batch_key":"original","epoch_key":"epoch",
        "lane":"history","items":[raw("one","1","2026-12-10T10:00:00Z")]}),
    )?;
    ingestion::receive(SOURCE, &original).await?;
    activate().await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 10).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    let replay = ingestion::receive(SOURCE, &original).await?;
    assert!(!replay.conflict);
    assert_eq!(replay.body["compacted"], true);
    assert_eq!(replay.body["review_required"], false);
    db::query!("SET CONSTRAINTS ALL DEFERRED").statement().await?;
    let pending = serde_json::to_vec(&json!({"protocol_version":"1","batch_key":"late","epoch_key":"epoch",
        "lane":"history","items":[raw("two","3","2026-12-10T10:02:00Z"),raw("three","8","2026-12-10T10:04:00Z")]}))?;
    let first = ingestion::receive(SOURCE, &pending).await?;
    assert_eq!(first.body["window_backfill"], true);
    assert_eq!(ingestion::receive(SOURCE, &pending).await?.body, first.body);
    legacy(vec![
        raw("one", "1", "2026-12-10T10:00:00Z"),
        raw("two", "3", "2026-12-10T10:02:00Z"),
    ])
    .await?;
    app.assert_database_has("sensor_reading_windows", json!({"sample_count":3,"value_sum":"12"}))
        .await;
    app.assert_database_has(
        "ingestion_work",
        json!({"batch_id":first.body["batch_id"],"state":"completed"}),
    )
    .await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 10).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    app.assert_database_count("readings", 0).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("ingestion_batch_items", 0).await;
    assert_eq!(ingestion::receive(SOURCE, &pending).await?.body, first.body);
    let changed = String::from_utf8(original)?.replace("\"state\":\"1\"", "\"state\":\"9\"");
    assert!(ingestion::receive(SOURCE, changed.as_bytes()).await?.conflict);
    assert_eq!(
        db::query!("SELECT incoming_payload FROM ingestion_conflicts")
            .scalar::<Vec<u8>>()
            .await?,
        Some(b"{}".to_vec())
    );
    Ok(())
}

#[laravel::test(app=configured)]
async fn late_history_preserves_complete_summaries_and_live_has_priority(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    activate().await?;
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window()]))
        .await
        .assert_ok();
    legacy(vec![raw("late-history", "3", "2026-12-10T10:02:00Z")]).await?;
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"value_sum":"12","origin":"summary_5m_v1"}),
    )
    .await;
    app.assert_database_count("reading_variants", 0).await;
    let mut live = raw("late-live", "7", "2026-12-10T10:02:00Z");
    live["namespace"] = json!("ha-report-v1");
    legacy(vec![live.clone()]).await?;
    legacy(vec![raw("another-history", "8", "2026-12-10T10:03:00Z")]).await?;
    legacy(vec![raw("another-history", "9", "2026-12-10T10:03:00Z")]).await?;
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":1,"value_sum":"7","lane":"live","conflicted":false}),
    )
    .await;
    live["state"] = json!("9");
    legacy(vec![live]).await?;
    app.assert_database_has("sensor_reading_windows", json!({"conflicted":true,"reviewed":true}))
        .await;
    app.assert_database_has(
        "ingestion_work",
        json!({"state":"blocked","last_error":"backfill_items_require_review"}),
    )
    .await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn corrected_observations_feed_a_protected_summary_without_retaining_originals(
    app: Application,
) -> laravel::Result<()> {
    let (_, actor, _) = setup(&app).await?;
    legacy(vec![
        raw("reviewed", "1", "2026-12-10T10:00:00Z"),
        raw("ordinary", "3", "2026-12-10T10:01:00Z"),
    ])
    .await?;
    let available = laravel::now();
    db::query!("UPDATE ingestion_work SET available_at={available}")
        .update()
        .await?;
    let claim = ingestion_processing::claim("history").await?.unwrap();
    assert_eq!(
        ingestion_processing::process(&claim).await?,
        ingestion_processing::Outcome::Completed
    );
    let variant = db::query!("SELECT id FROM reading_variants WHERE raw_state='1'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let correction = observation_versions::Correction {
        command_id: str::uuid(),
        expected_revision: 1,
        reason: "Confirmed correction".into(),
        interpretation: observation_versions::Interpretation {
            value_status: "numeric".into(),
            numeric_value: Some("5".into()),
            unit: Some("°C".into()),
            observed_at: Some("2026-12-10T10:00:00Z".parse()?),
            parse_error: None,
            quality: "recorded".into(),
            excluded: false,
        },
    };
    observation_versions::publish(variant, actor, &correction).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    activate().await?;
    reading_compaction::prepare_pruning(SOURCE).await?;
    while reading_compaction::prune_chunk(SOURCE, 10).await? {}
    reading_compaction::finish_pruning(SOURCE).await?;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("observation_versions", 0).await;
    let mean = db::query!("SELECT mean::text FROM sensor_reading_window_values")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(mean.parse::<laravel::numeric::Decimal>()?, 4.into());
    assert!(
        observation_versions::publish(variant, actor, &correction)
            .await
            .is_err()
    );
    app.travel(1.minutes());
    let mut automatic = delivery(vec![window()]);
    automatic["generated_at"] = json!("2026-12-10T12:01:00Z");
    app.post(ENDPOINT).token(TOKEN).json(automatic).await.assert_ok();
    let unchanged = db::query!("SELECT mean::text FROM sensor_reading_window_values")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(unchanged.parse::<laravel::numeric::Decimal>()?, 4.into());
    Ok(())
}
