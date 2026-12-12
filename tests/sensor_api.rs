use app::actions::{api_tokens, sensor_mappings};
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
async fn archiving_and_restoring_keep_mapping_history(app: Application) -> laravel::Result<()> {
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
                starts_at: None,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installation record".into(),
            }],
        },
    )
    .await?;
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
