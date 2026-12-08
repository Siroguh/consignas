use app::actions::{api_tokens, ingestion, ingestion_processing, sensor_mappings};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use serde_json::Value;

struct Setup {
    source: i64,
    sensor: i64,
    actor: i64,
    token: String,
}

async fn setup(write: bool) -> laravel::Result<Setup> {
    let installation = str::uuid();
    let source =
        db::query!("INSERT INTO sources(installation_key, name) VALUES ({installation}, 'API source') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap();
    let sensor = db::query!(
        "INSERT INTO sensors(source_id, entity_key, metric, name) VALUES ({source}, 'sensor.temperature', 'temperature', 'Temperature') RETURNING id"
    ).insert_returning_id().await?.unwrap();
    db::query!("INSERT INTO source_epochs(source_id, epoch_key, identity_contract) VALUES ({source}, 'capture-v1', '{{}}'::jsonb)")
        .insert().await?;
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Sensor operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Sensor API test", write, false, false, 30).await?;
    Ok(Setup {
        source,
        sensor,
        actor,
        token,
    })
}

fn command(revision: i32) -> Value {
    json!({"command_id": str::uuid(), "expected_revision": revision, "reason": "Operator correction"})
}

fn registration(source: i64) -> Value {
    json!({"command_id": str::uuid(), "source_id": source, "entity_key": "sensor.new_temperature",
        "metric": "temperature", "name": "New temperature sensor", "reason": "Register an additional sensor"})
}

fn report(key: &str, state: &str, timestamp: &str) -> Value {
    json!({"entity_key": "sensor.temperature", "namespace": "ha-report-v1", "event_key": key,
        "state": state, "unit": "°C", "timestamp": timestamp})
}

async fn receive(source: i64, reports: Vec<Value>) -> laravel::Result<()> {
    ingestion::receive(
        source,
        &serde_json::to_vec(&json!({"protocol_version": "1", "batch_key": str::uuid(),
        "epoch_key": "capture-v1", "lane": "live", "items": reports}))?,
    )
    .await?;
    Ok(())
}

fn readings_url(sensor: i64) -> String {
    format!("/api/sensors/{sensor}/readings?received_from=2026-12-01T00:00:00Z&received_to=2027-01-01T00:00:00Z")
}

#[laravel::test]
async fn registration_and_renaming_are_attributed_repeatable_and_revision_checked(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(true).await?;
    let input = registration(s.source);
    let response = app.post("/api/sensors").token(&s.token).json(input.clone()).await;
    response.assert_ok().assert_json_path("catalogue_revision", 1);
    let original: Value = response.json();
    let sensor = original["id"].as_i64().unwrap();
    let path = format!("/api/sensors/{sensor}");
    let mut rename = command(1);
    rename["name"] = json!("Temperature north wall");
    let renamed = app.patch(&path).token(&s.token).json(rename.clone()).await;
    renamed
        .assert_ok()
        .assert_json_path("catalogue_revision", 2)
        .assert_json_path("name", "Temperature north wall");
    app.patch(&path)
        .token(&s.token)
        .json(rename.clone())
        .await
        .assert_ok()
        .assert_exact_json(renamed.json());
    app.post("/api/sensors")
        .token(&s.token)
        .json(input)
        .await
        .assert_ok()
        .assert_exact_json(original);
    rename["command_id"] = json!(str::uuid());
    app.patch(&path).token(&s.token).json(rename).await.assert_status(409);
    app.post("/api/sensors")
        .token(&s.token)
        .json(registration(s.source))
        .await
        .assert_status(409);
    app.get(format!("{path}/changes"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.actor_id", s.actor)
        .assert_json_path("data.0.before.name", "New temperature sensor")
        .assert_json_path("data.0.after.name", "Temperature north wall");
    app.assert_database_count("sensor_changes", 2).await;
    app.assert_database_count("sensors", 2).await;
    Ok(())
}

#[laravel::test]
async fn archiving_and_restoring_keep_measurements_and_mapping_history(app: Application) -> laravel::Result<()> {
    let s = setup(true).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    sensor_mappings::publish(
        s.sensor,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 0,
            reason: "Place sensor".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: chamber,
                starts_at: "2026-12-01T00:00:00Z".parse()?,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installation record".into(),
            }],
        },
    )
    .await?;
    receive(s.source, vec![report("before-archive", "5", "2026-12-08T10:00:00Z")]).await?;
    let path = format!("/api/sensors/{}/archive", s.sensor);
    let archive = command(0);
    let archived = app.post(&path).token(&s.token).json(archive.clone()).await;
    archived.assert_ok().assert_json_path("catalogue_revision", 1);
    let archived: Value = archived.json();
    assert!(archived["archived_at"].is_string());
    app.get("/api/sensors")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("total", 0);
    app.get("/api/sensors?include_archived=true")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("total", 1);
    app.get(format!("/api/sensors/{}/mappings/1", s.sensor))
        .token(&s.token)
        .await
        .assert_ok();
    app.get(readings_url(s.sensor))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.delete(&path)
        .token(&s.token)
        .json(command(0))
        .await
        .assert_status(409);
    app.delete(&path)
        .token(&s.token)
        .json(command(1))
        .await
        .assert_ok()
        .assert_json_path("catalogue_revision", 2)
        .assert_json_path("archived_at", Value::Null);
    app.post(&path)
        .token(&s.token)
        .json(archive)
        .await
        .assert_ok()
        .assert_exact_json(archived);
    app.get("/api/sensors")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("total", 1);
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("sensor_mapping_revisions", 1).await;
    app.assert_database_count("sensor_changes", 2).await;
    Ok(())
}

#[laravel::test]
async fn sensor_writes_require_permission_and_reject_identity_changes(app: Application) -> laravel::Result<()> {
    let read = setup(false).await?;
    app.post("/api/sensors")
        .json(registration(read.source))
        .await
        .assert_status(401);
    app.post("/api/sensors")
        .token(&read.token)
        .json(registration(read.source))
        .await
        .assert_status(403);
    let mut rename = command(0);
    rename["name"] = json!("Changed");
    app.patch(format!("/api/sensors/{}", read.sensor))
        .token(&read.token)
        .json(rename.clone())
        .await
        .assert_status(403);
    app.post(format!("/api/sensors/{}/archive", read.sensor))
        .token(&read.token)
        .json(command(0))
        .await
        .assert_status(403);
    app.delete(format!("/api/sensors/{}/archive", read.sensor))
        .token(&read.token)
        .json(command(0))
        .await
        .assert_status(403);
    let (_, token) = api_tokens::issue(read.actor, "Writer", true, false, false, 30).await?;
    rename["metric"] = json!("humidity");
    app.patch(format!("/api/sensors/{}", read.sensor))
        .token(&token)
        .json(rename)
        .await
        .assert_status(422);
    let mut invalid = registration(read.source);
    invalid["metric"] = json!("pressure");
    app.post("/api/sensors")
        .token(&token)
        .json(invalid)
        .await
        .assert_invalid(&["metric"]);
    app.post("/api/sensors")
        .token(&token)
        .json(registration(999999))
        .await
        .assert_status(404);
    app.assert_database_count("sensor_changes", 0).await;
    Ok(())
}

#[laravel::test]
async fn an_archived_source_cannot_receive_new_or_reactivated_sensors(app: Application) -> laravel::Result<()> {
    let s = setup(true).await?;
    app.post(format!("/api/sensors/{}/archive", s.sensor))
        .token(&s.token)
        .json(command(0))
        .await
        .assert_ok();
    db::query!("UPDATE sources SET archived_at = CURRENT_TIMESTAMP WHERE id = {s.source}")
        .update()
        .await?;
    app.post("/api/sensors")
        .token(&s.token)
        .json(registration(s.source))
        .await
        .assert_status(409);
    app.delete(format!("/api/sensors/{}/archive", s.sensor))
        .token(&s.token)
        .json(command(1))
        .await
        .assert_status(409);
    app.get("/api/sources")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("total", 0);
    app.get("/api/sources?include_archived=true")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("total", 1);
    app.assert_database_count("sensor_changes", 1).await;
    Ok(())
}

#[laravel::test]
async fn readings_keep_exact_values_bad_timestamps_and_conflicting_variants(app: Application) -> laravel::Result<()> {
    let s = setup(true).await?;
    let time = "2026-12-08T10:00:00Z";
    receive(
        s.source,
        vec![
            report("same", "5.123456789012345678901234567890", time),
            report("equal-but-distinct", "5.123456789012345678901234567890", time),
            report("unavailable", "unavailable", time),
            report("broken-time", "7", "broken clock"),
        ],
    )
    .await?;
    receive(s.source, vec![report("same", "8", time)]).await?;
    let path = readings_url(s.sensor);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 5)
        .assert_json_path("data.0.observation", Value::Null)
        .assert_json_path("data.0.first_batch_processing.state", "pending");
    ingestion_processing::run(10).await?;
    let response = app.get(&path).token(&s.token).await;
    response.assert_ok().assert_json_count_at("data", 5);
    let rows = response.json()["data"].as_array().unwrap().clone();
    assert_eq!(rows.iter().filter(|row| row["conflicted"] == true).count(), 2);
    let exact = rows
        .iter()
        .find(|row| row["event_key"] == "equal-but-distinct")
        .unwrap();
    assert_eq!(
        exact["observation"]["numeric_value"],
        "5.123456789012345678901234567890"
    );
    let broken = rows.iter().find(|row| row["event_key"] == "broken-time").unwrap();
    assert_eq!(broken["source_timestamp"], "broken clock");
    assert!(broken["observed_at"].is_null());
    let first = app.get(format!("{path}&limit=3")).token(&s.token).await;
    first.assert_ok().assert_json_count_at("data", 3);
    let cursor = first.json()["next_after"].as_i64().unwrap();
    app.get(format!("{path}&limit=3&after={cursor}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("next_after", Value::Null);
    let other = setup(false).await?;
    app.get(readings_url(other.sensor))
        .token(&other.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    Ok(())
}

#[laravel::test]
async fn processing_status_distinguishes_interpretations_from_blocked_batch_custody(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(true).await?;
    receive(
        s.source,
        vec![
            report("valid", "unknown", "2026-12-08T10:00:00Z"),
            json!({"malformed": true}),
        ],
    )
    .await?;
    app.get(format!("/api/sensors/{}/processing", s.sensor))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status.variants", 1)
        .assert_json_path("status.interpreted_variants", 0)
        .assert_json_path("status.batches_by_state.pending", 1);
    ingestion_processing::run(10).await?;
    app.get(format!("/api/sensors/{}/processing", s.sensor))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status.interpreted_variants", 1)
        .assert_json_path("status.batches_by_state.blocked", 1);
    app.get(format!("/api/sources/{}/processing", s.source))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status.quarantined_items", 1)
        .assert_json_path("status.batches_by_state.blocked", 1);
    app.get(readings_url(s.sensor))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.observation.value_status", "unknown")
        .assert_json_path("data.0.first_batch_processing.state", "blocked");
    Ok(())
}

#[laravel::test]
async fn audit_rows_are_immutable_and_reading_queries_fail_on_invalid_windows(app: Application) -> laravel::Result<()> {
    let s = setup(true).await?;
    app.post("/api/sensors")
        .token(&s.token)
        .json(registration(s.source))
        .await
        .assert_ok();
    let rewritten: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE sensor_changes SET reason = 'Rewritten audit'")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(rewritten.is_err());
    for path in [
        format!("/api/sensors/{}/readings", s.sensor),
        format!(
            "/api/sensors/{}/readings?received_from=broken&received_to=2027-01-01T00:00:00Z",
            s.sensor
        ),
        format!(
            "/api/sensors/{}/readings?received_from=2027-01-01T00:00:00Z&received_to=2026-01-01T00:00:00Z",
            s.sensor
        ),
    ] {
        app.get(path).token(&s.token).await.assert_status(400);
    }
    for path in [
        "/api/sources".to_owned(),
        readings_url(s.sensor),
        format!("/api/sensors/{}/processing", s.sensor),
        format!("/api/sources/{}/processing", s.source),
        format!("/api/sensors/{}/changes", s.sensor),
    ] {
        app.get(path)
            .header("Accept", "application/json")
            .await
            .assert_status(401);
    }
    Ok(())
}
