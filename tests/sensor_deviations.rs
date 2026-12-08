use app::actions::{api_tokens, ingestion, ingestion_processing};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

struct Setup {
    source: i64,
    sensor: i64,
    actor: i64,
    token: String,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    setup_metric(app, "temperature").await
}

async fn setup_metric(app: &Application, metric: &str) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ({installation},'Deviation source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    let sensor = db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({source},'sensor.deviation',{metric},'Deviation sensor') RETURNING id")
        .insert_returning_id().await?.unwrap();
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES ({source},'capture-v1','{{}}'::jsonb)"
    )
    .insert()
    .await?;
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Deviation operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Deviation reader", false, false, false, 30).await?;
    Ok(Setup {
        source,
        sensor,
        actor,
        token,
    })
}

fn report(key: &str, value: &str, timestamp: &str) -> Value {
    json!({"entity_key":"sensor.deviation","namespace":"ha-report-v1","event_key":key,
        "state":value,"unit":"°C","timestamp":timestamp})
}

async fn receive(s: &Setup, reports: Vec<Value>) -> laravel::Result<()> {
    ingestion::receive(
        s.source,
        &serde_json::to_vec(&json!({"protocol_version":"1","batch_key":str::uuid(),
        "epoch_key":"capture-v1","lane":"live","items":reports}))?,
    )
    .await?;
    let now = laravel::now();
    db::query!(
        "UPDATE ingestion_work w SET available_at = {now} FROM ingestion_batches b
        WHERE b.id = w.batch_id AND b.source_id = {s.source} AND w.state = 'pending'"
    )
    .update()
    .await?;
    ingestion_processing::run(10).await?;
    Ok(())
}

fn url(sensor: i64, from: &str, to: &str, settings: &str) -> String {
    format!(
        "/api/sensors/{sensor}/deviations?from={}&to={}&{settings}",
        from.replace('+', "%2B"),
        to.replace('+', "%2B")
    )
}

async fn evaluate(app: &Application, s: &Setup, from: &str, to: &str, settings: &str) -> Value {
    let response = app.get(url(s.sensor, from, to, settings)).token(&s.token).await;
    response
        .assert_ok()
        .assert_json_path("bounds", "inclusive")
        .assert_json_path("missing_policy", "assume_outside_range");
    let result = response.json();
    assert_eq!(
        result["outside_microseconds"].as_i64().unwrap(),
        result["measured_outside_microseconds"].as_i64().unwrap()
            + result["assumed_outside_microseconds"].as_i64().unwrap()
    );
    let total =
        (to.parse::<Timestamp>().unwrap().as_nanosecond() - from.parse::<Timestamp>().unwrap().as_nanosecond()) / 1000;
    assert_eq!(
        i128::from(
            result["outside_microseconds"].as_i64().unwrap() + result["within_range_microseconds"].as_i64().unwrap()
        ),
        total
    );
    result
}

#[laravel::test]
async fn missing_data_alone_reaches_the_provisional_eight_hour_threshold(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let before = evaluate(
        &app,
        &s,
        "2026-12-08T00:00:00Z",
        "2026-12-08T07:59:59.999999Z",
        "minimum=4&maximum=8",
    )
    .await;
    assert!(before["episodes"][0]["threshold_reached_at"].is_null());
    let at = evaluate(
        &app,
        &s,
        "2026-12-08T00:00:00Z",
        "2026-12-08T08:00:00Z",
        "minimum=4&maximum=8",
    )
    .await;
    assert_eq!(at["limits"]["duration_hours"], "8");
    assert_eq!(at["episodes"][0]["threshold_reached_at"], "2026-12-08T08:00:00Z");
    assert_eq!(at["assumed_outside_microseconds"], 28_800_000_000_i64);
    assert_eq!(at["measured_outside_microseconds"], 0);
    assert!(at["coverage"]["intervals"][0]["numeric_value"].is_null());
    assert_eq!(at["coverage"]["intervals"][0]["evidence"], json!([]));
    app.assert_database_count("readings", 0).await;
    Ok(())
}

#[laravel::test]
async fn exact_limits_are_inside_and_decimal_values_just_outside_are_not_rounded(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(
        &s,
        vec![
            report("min", "4.000", "2026-12-08T08:00:00Z"),
            report("max", "8.00", "2026-12-08T09:00:00Z"),
            report("below", "3.999999999999999999999999", "2026-12-08T10:00:00Z"),
            report("above", "8.000000000000000000000001", "2026-12-08T11:00:00Z"),
        ],
    )
    .await?;
    let result = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T12:00:00Z",
        "minimum=4&maximum=8&duration_hours=2",
    )
    .await;
    assert_eq!(result["within_range_microseconds"], 7_200_000_000_i64);
    assert_eq!(result["measured_outside_microseconds"], 7_200_000_000_i64);
    assert_eq!(result["assumed_outside_microseconds"], 0);
    assert_eq!(result["episodes"].as_array().unwrap().len(), 1);
    assert_eq!(result["episodes"][0]["threshold_reached_at"], "2026-12-08T12:00:00Z");
    assert_eq!(result["episodes"][0]["left_censored"], false);
    Ok(())
}

#[laravel::test]
async fn humidity_uses_percent_limits_and_unknown_reports_count_as_missing(app: Application) -> laravel::Result<()> {
    let s = setup_metric(&app, "humidity").await?;
    let mut lower = report("lower", "60", "2026-12-08T08:00:00Z");
    lower["unit"] = json!("%");
    let mut unknown = report("unknown", "unknown", "2026-12-08T08:20:00Z");
    unknown["unit"] = json!("%");
    let mut upper = report("upper", "80", "2026-12-08T09:00:00Z");
    upper["unit"] = json!("%");
    receive(&s, vec![lower, unknown, upper]).await?;
    let result = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T10:00:00Z",
        "minimum=60&maximum=80&duration_hours=0.5",
    )
    .await;
    assert_eq!(result["measured_outside_microseconds"], 0);
    assert_eq!(result["assumed_outside_microseconds"], 2_400_000_000_i64);
    assert_eq!(result["episodes"][0]["threshold_reached_at"], "2026-12-08T08:50:00Z");
    assert_eq!(result["coverage"]["intervals"][1]["reason"], "unknown");
    for settings in ["minimum=-1&maximum=80", "minimum=60&maximum=101"] {
        app.get(url(s.sensor, "2026-12-08T08:00:00Z", "2026-12-08T10:00:00Z", settings))
            .token(&s.token)
            .await
            .assert_status(422);
    }
    Ok(())
}

#[laravel::test]
async fn a_covered_good_reading_counts_as_good_until_its_hour_expires(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&s, vec![report("good", "6", "2026-12-08T02:00:00Z")]).await?;
    let result = evaluate(
        &app,
        &s,
        "2026-12-08T02:00:00Z",
        "2026-12-08T12:00:00Z",
        "minimum=4&maximum=8",
    )
    .await;
    assert_eq!(result["within_range_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["assumed_outside_microseconds"], 32_400_000_000_i64);
    assert_eq!(result["episodes"][0]["from"], "2026-12-08T03:00:00Z");
    assert_eq!(result["episodes"][0]["threshold_reached_at"], "2026-12-08T11:00:00Z");
    assert_eq!(result["coverage"]["intervals"][1]["reason"], "no_recent_reading");
    assert!(result["coverage"]["intervals"][1]["numeric_value"].is_null());
    Ok(())
}

#[laravel::test]
async fn missing_data_bridges_bad_readings_and_only_a_good_reading_resets_the_clock(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(
        &s,
        vec![
            report("bad", "9", "2026-12-08T08:00:00Z"),
            report("offline", "unavailable", "2026-12-08T08:30:00Z"),
            report("still-bad", "3", "2026-12-08T09:00:00Z"),
            report("good", "4", "2026-12-08T09:30:00Z"),
            report("new-bad", "9", "2026-12-08T10:00:00Z"),
            report("good-again", "8", "2026-12-08T10:15:00Z"),
        ],
    )
    .await?;
    let result = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T11:00:00Z",
        "minimum=4&maximum=8&duration_hours=1",
    )
    .await;
    assert_eq!(result["episodes"].as_array().unwrap().len(), 2);
    assert_eq!(result["episodes"][0]["threshold_reached_at"], "2026-12-08T09:00:00Z");
    assert_eq!(result["episodes"][0]["to"], "2026-12-08T09:30:00Z");
    assert_eq!(
        result["episodes"][0]["measured_outside_microseconds"],
        3_600_000_000_i64
    );
    assert_eq!(result["episodes"][0]["assumed_outside_microseconds"], 1_800_000_000_i64);
    assert_eq!(result["episodes"][0]["right_censored"], false);
    assert!(result["episodes"][1]["threshold_reached_at"].is_null());
    assert_eq!(result["intervals"][1]["state"], "missing_assumed_outside");
    assert_eq!(result["coverage"]["intervals"][1]["reason"], "unavailable");
    Ok(())
}

#[laravel::test]
async fn late_readings_and_immutable_corrections_recalculate_the_same_window(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let first = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T10:00:00Z",
        "minimum=4&maximum=8&duration_hours=1",
    )
    .await;
    assert_eq!(first["episodes"][0]["threshold_reached_at"], "2026-12-08T09:00:00Z");
    receive(&s, vec![report("late", "6", "2026-12-08T08:30:00Z")]).await?;
    let recovered = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T10:00:00Z",
        "minimum=4&maximum=8&duration_hours=1",
    )
    .await;
    assert_eq!(recovered["episodes"].as_array().unwrap().len(), 2);
    assert!(
        recovered["episodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|episode| episode["threshold_reached_at"].is_null())
    );
    let observation = recovered["coverage"]["intervals"][1]["evidence"][0]["observation_id"]
        .as_i64()
        .unwrap();
    let corrected = db::query!("INSERT INTO observation_versions(source_id,reading_id,variant_id,revision,previous_id,change_key,
        actor_id,recorded_at,reason,normalizer_version,value_status,numeric_value,unit,observed_at,parse_error)
        SELECT source_id,reading_id,variant_id,2,id,'correct-value',{s.actor},recorded_at,'Correct interpreted value',
            normalizer_version,value_status,9,unit,observed_at,parse_error FROM observation_versions WHERE id = {observation} RETURNING id")
        .insert_returning_id().await?.unwrap();
    let revised = evaluate(
        &app,
        &s,
        "2026-12-08T08:00:00Z",
        "2026-12-08T10:00:00Z",
        "minimum=4&maximum=8&duration_hours=1",
    )
    .await;
    assert_eq!(revised["episodes"].as_array().unwrap().len(), 1);
    assert_eq!(revised["episodes"][0]["threshold_reached_at"], "2026-12-08T09:00:00Z");
    assert_eq!(
        revised["coverage"]["intervals"][1]["evidence"][0]["observation_id"],
        corrected
    );
    app.assert_database_count("observation_versions", 2).await;
    app.assert_database_count("readings", 1).await;
    Ok(())
}

#[laravel::test]
async fn duration_uses_elapsed_time_and_window_edges_do_not_claim_physical_episode_boundaries(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    for (from, to, threshold) in [
        (
            "2026-03-29T01:30:00+01:00",
            "2026-03-29T04:30:00+02:00",
            "2026-03-29T02:30:00Z",
        ),
        (
            "2026-10-25T02:30:00+02:00",
            "2026-10-25T03:30:00+01:00",
            "2026-10-25T02:30:00Z",
        ),
    ] {
        let result = evaluate(&app, &s, from, to, "minimum=4&maximum=8&duration_hours=2").await;
        assert_eq!(result["episodes"][0]["threshold_reached_at"], threshold);
        assert_eq!(result["episodes"][0]["left_censored"], true);
        assert_eq!(result["episodes"][0]["right_censored"], true);
        assert_eq!(result["scope"], "requested_sensor_window");
    }
    Ok(())
}

#[laravel::test]
async fn deviation_queries_require_authentication_and_valid_limits_duration_and_window(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let from = "2026-12-08T08:00:00Z";
    let to = "2026-12-08T10:00:00Z";
    app.get(url(s.sensor, from, to, "minimum=4&maximum=8"))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    for settings in [
        "minimum=8&maximum=4",
        "minimum=NaN&maximum=8",
        "minimum=4&maximum=8&duration_hours=0",
        "minimum=4&maximum=8&duration_hours=-1",
        "minimum=4&maximum=8&duration_hours=1e2",
        "minimum=4&maximum=8&duration_hours=0.00000000001",
        "minimum=4&maximum=8&duration_hours=9999999999999999",
    ] {
        app.get(url(s.sensor, from, to, settings))
            .token(&s.token)
            .await
            .assert_status(422);
    }
    for (from, to) in [
        (to, from),
        (from, from),
        (from, "2026-12-09T00:00:00Z"),
        ("2026-01-01T00:00:00Z", to),
    ] {
        app.get(url(s.sensor, from, to, "minimum=4&maximum=8"))
            .token(&s.token)
            .await
            .assert_status(422);
    }
    app.get(url(i64::MAX, from, to, "minimum=4&maximum=8"))
        .token(&s.token)
        .await
        .assert_status(404);
    let custom = evaluate(&app, &s, from, to, "minimum=4&maximum=8&duration_hours=0.5").await;
    assert_eq!(custom["episodes"][0]["threshold_reached_at"], "2026-12-08T08:30:00Z");
    Ok(())
}
