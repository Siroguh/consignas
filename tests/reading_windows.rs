use app::actions::{api_tokens, reading_windows};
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
    db::query!("INSERT INTO source_epochs(source_id,epoch_key) VALUES ({SOURCE},'epoch')")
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

fn delivery(windows: Vec<Value>) -> Value {
    json!({"protocol_version":reading_windows::POLICY,"epoch_key":"epoch","lane":"history","generated_at":"2026-12-10T11:00:00Z","windows":windows})
}

#[laravel::test(app=configured)]
async fn window_delivery_is_authenticated_compact_and_idempotent(app: Application) -> laravel::Result<()> {
    let (sensor, _, token) = setup(&app).await?;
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
async fn same_lane_replay_cannot_replace_a_newer_complete_invalid_window(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    let mut invalid = delivery(vec![window()]);
    invalid["generated_at"] = json!("2026-12-10T11:05:00Z");
    let w = &mut invalid["windows"][0];
    w["numeric_count"] = json!(0);
    w["value_sum"] = json!("0");
    w["minimum"] = Value::Null;
    w["maximum"] = Value::Null;
    app.post(ENDPOINT).token(TOKEN).json(invalid).await.assert_ok();
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window()]))
        .await
        .assert_ok();
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"numeric_count":0,"revision":1}),
    )
    .await;
    Ok(())
}

#[laravel::test(app=configured)]
async fn coverage_keeps_empty_invalid_and_boundary_windows_distinct(app: Application) -> laravel::Result<()> {
    let (sensor, _, token) = setup(&app).await?;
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
    let period = "from=2026-12-10T10:00:00Z&to=2026-12-10T10:25:00Z";
    let path = format!("/api/ingestion/quality?{period}");
    app.get(&path).token(&token).await.assert_status(401);
    let gaps = app.get(&path).token(TOKEN).await;
    gaps.assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("data.1.reason", "invalid")
        .assert_json_path("data.2.windows", 2);
    app.get(format!("/api/sensors/{sensor}/quality?{period}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_exact_json(gaps.json());
    app.get("/api/ingestion/quality?to=2026-12-10T12:00:00Z")
        .token(TOKEN)
        .await
        .assert_status(422);
    app.get(format!(
        "/api/sensors/{sensor}/coverage?from=2026-12-10T10:01:00Z&to=2026-12-10T10:05:00Z"
    ))
    .token(&token)
    .await
    .assert_ok()
    .assert_json_path("intervals.0.reason", "partial_aggregate_window");
    Ok(())
}

#[laravel::test(app = configured)]
async fn live_and_recorder_windows_never_add_the_same_interval_twice(app: Application) -> laravel::Result<()> {
    setup(&app).await?;
    let mut live = delivery(vec![window()]);
    live["lane"] = json!("live");
    live["windows"][0]["value_sum"] = json!("15");
    app.post(ENDPOINT).token(TOKEN).json(live).await.assert_ok();
    app.post(ENDPOINT)
        .token(TOKEN)
        .json(delivery(vec![window()]))
        .await
        .assert_ok();
    app.assert_database_has(
        "sensor_reading_windows",
        json!({"sample_count":3,"value_sum":"15","lane":"live"}),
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
