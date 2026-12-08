use app::actions::{api_tokens, ingestion, ingestion_processing};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Setup {
    source: i64,
    sensor: i64,
    actor: i64,
    token: String,
}

async fn setup(app: &Application, metric: &str) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key, name) VALUES ({installation}, 'Coverage source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    let sensor = db::query!("INSERT INTO sensors(source_id, entity_key, metric, name) VALUES ({source}, 'sensor.coverage', {metric}, 'Coverage sensor') RETURNING id")
        .insert_returning_id().await?.unwrap();
    db::query!("INSERT INTO source_epochs(source_id, epoch_key, identity_contract) VALUES ({source}, 'capture-v1', '{{}}'::jsonb)").insert().await?;
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Coverage operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Coverage reader", false, false, false, 30).await?;
    Ok(Setup {
        source,
        sensor,
        actor,
        token,
    })
}

fn report(key: &str, state: &str, timestamp: &str) -> Value {
    json!({"entity_key":"sensor.coverage", "namespace":"ha-report-v1", "event_key":key,
        "state":state, "unit":"°C", "timestamp":timestamp})
}

async fn receive(s: &Setup, reports: Vec<Value>) -> laravel::Result<()> {
    ingestion::receive(
        s.source,
        &serde_json::to_vec(&json!({"protocol_version":"1", "batch_key":str::uuid(),
        "epoch_key":"capture-v1", "lane":"live", "items":reports}))?,
    )
    .await?;
    let now = laravel::now();
    db::query!(
        "UPDATE ingestion_work w SET available_at = {now} FROM ingestion_batches b
        WHERE b.id = w.batch_id AND b.source_id = {s.source} AND w.state = 'pending'"
    )
    .update()
    .await?;
    Ok(())
}

fn url(sensor: i64, from: &str, to: &str) -> String {
    format!(
        "/api/sensors/{sensor}/coverage?from={}&to={}",
        from.replace('+', "%2B"),
        to.replace('+', "%2B")
    )
}

async fn coverage(app: &Application, s: &Setup, from: &str, to: &str) -> Value {
    let response = app.get(url(s.sensor, from, to)).token(&s.token).await;
    response
        .assert_ok()
        .assert_json_path("max_silence_seconds", 3600)
        .assert_json_path("time_basis", "observed_at");
    let body = response.json();
    let intervals = body["intervals"].as_array().unwrap();
    let mut cursor: Timestamp = from.parse().unwrap();
    let mut covered = 0;
    let mut missing = 0;
    for interval in intervals {
        let start: Timestamp = interval["from"].as_str().unwrap().parse().unwrap();
        let end: Timestamp = interval["to"].as_str().unwrap().parse().unwrap();
        assert_eq!(cursor, start);
        assert!(start < end);
        let duration = interval["duration_microseconds"].as_i64().unwrap();
        assert_eq!(
            i128::from(duration),
            (end.as_nanosecond() - start.as_nanosecond()) / 1000
        );
        if interval["state"] == "covered" {
            covered += duration;
        } else {
            missing += duration;
            assert!(interval["numeric_value"].is_null());
        }
        cursor = end;
    }
    assert_eq!(cursor, to.parse::<Timestamp>().unwrap());
    assert_eq!(body["covered_microseconds"], covered);
    assert_eq!(body["missing_microseconds"], missing);
    body
}

#[laravel::test]
async fn a_reading_expires_after_one_hour_and_the_tail_remains_missing(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(
        &s,
        vec![report(
            "one",
            "5.123456789012345678901234567890",
            "2026-12-08T10:00:00Z",
        )],
    )
    .await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["covered_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["missing_microseconds"], 3_600_000_000_i64);
    assert_eq!(
        result["intervals"][0]["numeric_value"],
        "5.123456789012345678901234567890"
    );
    assert_eq!(result["intervals"][1]["from"], "2026-12-08T11:00:00Z");
    assert_eq!(result["intervals"][1]["reason"], "no_recent_reading");
    assert_eq!(result["intervals"][0]["evidence"], result["intervals"][1]["evidence"]);
    receive(&s, vec![report("late-history", "6", "2026-12-08T11:30:00Z")]).await?;
    ingestion_processing::run(10).await?;
    let recovered = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(recovered["missing_microseconds"], 1_800_000_000_i64);
    assert_eq!(recovered["intervals"][0], result["intervals"][0]);
    assert_eq!(recovered["intervals"][1]["to"], "2026-12-08T11:30:00Z");
    Ok(())
}

#[laravel::test]
async fn exact_hourly_reports_keep_coverage_but_one_microsecond_late_leaves_a_gap(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(
        &s,
        vec![
            report("nine", "5", "2026-12-08T09:00:00Z"),
            report("ten", "5", "2026-12-08T10:00:00Z"),
            report("eleven", "5", "2026-12-08T11:00:00.000001Z"),
        ],
    )
    .await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &s, "2026-12-08T09:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["missing_microseconds"], 1);
    assert_eq!(result["covered_microseconds"], 10_799_999_999_i64);
    assert_eq!(result["intervals"].as_array().unwrap().len(), 4);
    assert_eq!(result["intervals"][2]["duration_microseconds"], 1);
    app.assert_database_count("readings", 3).await;
    Ok(())
}

#[laravel::test]
async fn coverage_uses_the_preceding_reading_without_restarting_its_hour_at_the_query_boundary(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(&s, vec![report("before", "5", "2026-12-08T09:00:00Z")]).await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &s, "2026-12-08T09:30:00Z", "2026-12-08T11:00:00Z").await;
    assert_eq!(result["covered_microseconds"], 1_800_000_000_i64);
    assert_eq!(result["intervals"][0]["observed_at"], "2026-12-08T09:00:00Z");
    assert_eq!(result["intervals"][1]["from"], "2026-12-08T10:00:00Z");
    let expired = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T11:00:00Z").await;
    assert_eq!(expired["covered_microseconds"], 0);
    Ok(())
}

#[laravel::test]
async fn equal_new_reports_refresh_coverage_but_retransmission_and_late_receipt_do_not(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    let earlier = report("one", "5", "2026-12-08T10:00:00Z");
    let later = report("two", "5", "2026-12-08T10:45:00Z");
    receive(&s, vec![later.clone(), earlier]).await?;
    ingestion_processing::run(10).await?;
    let before = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(before["missing_microseconds"], 900_000_000_i64);
    assert_eq!(before["intervals"][2]["from"], "2026-12-08T11:45:00Z");
    receive(&s, vec![later]).await?;
    ingestion_processing::run(10).await?;
    let after = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(before, after);
    app.assert_database_count("readings", 2).await;
    app.assert_database_count("observation_versions", 2).await;
    Ok(())
}

#[laravel::test]
async fn unavailable_unknown_and_invalid_reports_interrupt_coverage_immediately(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(
        &s,
        vec![
            report("one", "5", "2026-12-08T10:00:00Z"),
            report("offline", "unavailable", "2026-12-08T10:20:00Z"),
            report("unknown", "unknown", "2026-12-08T10:30:00Z"),
            report("invalid", "broken", "2026-12-08T10:40:00Z"),
            report("recovered", "8", "2026-12-08T11:00:00Z"),
        ],
    )
    .await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["missing_microseconds"], 2_400_000_000_i64);
    for (index, reason) in [(1, "unavailable"), (2, "unknown"), (3, "invalid_value")] {
        assert_eq!(result["intervals"][index]["state"], "missing");
        assert_eq!(result["intervals"][index]["reason"], reason);
    }
    assert_eq!(result["intervals"][4]["state"], "covered");
    Ok(())
}

#[laravel::test]
async fn conflicting_identities_and_simultaneous_different_values_are_not_silently_selected(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(
        &s,
        vec![
            report("one", "5", "2026-12-08T09:00:00Z"),
            report("equal", "5.00", "2026-12-08T09:00:00Z"),
            report("left", "6", "2026-12-08T09:30:00Z"),
            report("right", "7", "2026-12-08T09:30:00Z"),
            report("conflict", "5", "2026-12-08T10:00:00Z"),
            report("conflict", "8", "2026-12-08T10:00:00Z"),
            report("recovered", "8", "2026-12-08T10:30:00Z"),
        ],
    )
    .await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &s, "2026-12-08T09:00:00Z", "2026-12-08T11:00:00Z").await;
    assert_eq!(result["covered_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["intervals"][0]["evidence"].as_array().unwrap().len(), 2);
    assert_eq!(result["intervals"][1]["reason"], "ambiguous_timestamp");
    assert_eq!(result["intervals"][2]["reason"], "conflicting_report");
    app.assert_database_count("readings", 6).await;
    app.assert_database_count("reading_variants", 7).await;
    Ok(())
}

#[laravel::test]
async fn unprocessed_reports_do_not_extend_old_values_and_untimed_reports_are_exposed(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(&s, vec![report("old", "5", "2026-12-08T09:45:00Z")]).await?;
    ingestion_processing::run(10).await?;
    receive(
        &s,
        vec![
            report("new", "8", "2026-12-08T10:00:00Z"),
            report("untimed", "9", "bad-timestamp"),
        ],
    )
    .await?;
    let pending = coverage(&app, &s, "2026-12-08T09:45:00Z", "2026-12-08T10:30:00Z").await;
    assert_eq!(pending["covered_microseconds"], 900_000_000_i64);
    assert_eq!(pending["intervals"][1]["reason"], "pending_interpretation");
    assert_eq!(pending["unplaced_report_count"], 1);
    ingestion_processing::run(10).await?;
    let processed = coverage(&app, &s, "2026-12-08T09:45:00Z", "2026-12-08T10:30:00Z").await;
    assert_eq!(processed["missing_microseconds"], 0);
    assert_eq!(processed["unplaced_report_count"], 1);
    assert_eq!(processed["intervals"][1]["numeric_value"], "8");
    Ok(())
}

#[laravel::test]
async fn coverage_uses_latest_observation_corrections_without_erasing_previous_evidence(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(&s, vec![report("one", "5", "2026-12-08T10:00:00Z")]).await?;
    ingestion_processing::run(10).await?;
    let original = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    let observation = original["intervals"][0]["evidence"][0]["observation_id"]
        .as_i64()
        .unwrap();
    let corrected = db::query!("INSERT INTO observation_versions(source_id, reading_id, variant_id, revision, previous_id, change_key,
        actor_id, recorded_at, reason, normalizer_version, value_status, numeric_value, unit, observed_at, parse_error)
        SELECT source_id, reading_id, variant_id, 2, id, 'correct-timestamp', {s.actor}, recorded_at,
            'Correct the recorded time', normalizer_version, value_status, numeric_value, unit,
            '2026-12-08T11:00:00Z'::timestamptz, parse_error FROM observation_versions WHERE id = {observation} RETURNING id")
        .insert_returning_id().await?.unwrap();
    let result = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["intervals"][0]["state"], "missing");
    assert_eq!(result["intervals"][1]["state"], "covered");
    assert_eq!(result["intervals"][1]["evidence"][0]["observation_id"], corrected);
    let clipped = coverage(&app, &s, "2026-12-08T11:30:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(clipped["covered_microseconds"], 1_800_000_000_i64);
    assert_eq!(clipped["intervals"][0]["evidence"][0]["observation_id"], corrected);
    app.assert_database_count("observation_versions", 2).await;
    app.assert_database_count("readings", 1).await;
    Ok(())
}

#[laravel::test]
async fn one_hour_is_elapsed_sensor_time_across_both_madrid_dst_transitions(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    receive(
        &s,
        vec![
            report("spring", "5", "2026-03-29T01:30:00+01:00"),
            report("autumn", "5", "2026-10-25T02:30:00+02:00"),
        ],
    )
    .await?;
    ingestion_processing::run(10).await?;
    for (from, to) in [
        ("2026-03-29T01:30:00+01:00", "2026-03-29T04:30:00+02:00"),
        ("2026-10-25T02:30:00+02:00", "2026-10-25T03:30:00+01:00"),
    ] {
        let result = coverage(&app, &s, from, to).await;
        assert_eq!(result["covered_microseconds"], 3_600_000_000_i64);
        assert_eq!(result["missing_microseconds"], 3_600_000_000_i64);
    }
    Ok(())
}

#[laravel::test]
async fn coverage_requires_matching_units_and_never_uses_another_sensors_readings(
    app: Application,
) -> laravel::Result<()> {
    let temperature = setup(&app, "temperature").await?;
    let humidity = setup(&app, "humidity").await?;
    receive(&temperature, vec![report("temperature", "5", "2026-12-08T10:00:00Z")]).await?;
    let mut valid = report("humidity", "70", "2026-12-08T11:00:00Z");
    valid["unit"] = json!("%");
    receive(
        &humidity,
        vec![report("wrong-unit", "70", "2026-12-08T10:00:00Z"), valid],
    )
    .await?;
    ingestion_processing::run(10).await?;
    let result = coverage(&app, &humidity, "2026-12-08T09:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["covered_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["intervals"][0]["reason"], "no_recent_reading");
    assert_eq!(result["intervals"][1]["reason"], "unsupported_unit");
    assert_eq!(result["intervals"][2]["numeric_value"], "70");
    assert_eq!(result["intervals"][2]["unit"], "%");
    Ok(())
}

#[laravel::test]
async fn coverage_requires_authentication_and_a_bounded_non_future_window(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "temperature").await?;
    app.get(url(s.sensor, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z"))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    for (from, to) in [
        ("2026-12-08T12:00:00Z", "2026-12-08T10:00:00Z"),
        ("2026-12-08T12:00:00Z", "2026-12-08T12:00:00Z"),
        ("2026-12-08T10:00:00Z", "2026-12-08T12:00:01Z"),
        ("2026-10-01T10:00:00Z", "2026-12-08T12:00:00Z"),
        ("2026-12-08T10:00:00.000000001Z", "2026-12-08T12:00:00Z"),
    ] {
        app.get(url(s.sensor, from, to))
            .token(&s.token)
            .await
            .assert_status(422);
    }
    app.get(format!("/api/sensors/{}/coverage", s.sensor))
        .token(&s.token)
        .await
        .assert_status(400);
    app.get(url(i64::MAX, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z"))
        .token(&s.token)
        .await
        .assert_status(404);
    let result = coverage(&app, &s, "2026-12-08T10:00:00Z", "2026-12-08T12:00:00Z").await;
    assert_eq!(result["covered_microseconds"], 0);
    assert_eq!(result["missing_microseconds"], 7_200_000_000_i64);
    assert_eq!(result["intervals"].as_array().unwrap().len(), 1);
    Ok(())
}
