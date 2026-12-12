use app::actions::{api_tokens, sensor_mappings};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use serde_json::Value;

struct Catalogue {
    source: i64,
    actor: i64,
    sensor: i64,
    chamber: i64,
    token_id: i64,
    token: String,
}

async fn catalogue(write: bool) -> laravel::Result<Catalogue> {
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key, name) VALUES ({installation}, 'API test source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'API operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-413'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let mut sensor = 0;
    for position in 1..=4 {
        let key = format!("sensor.temperature_{position}");
        sensor=db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({source},{key},'temperature','T') RETURNING id").insert_returning_id().await?.unwrap();
        sensor_mappings::publish(
            sensor,
            actor,
            &sensor_mappings::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Installation".into(),
                intervals: vec![sensor_mappings::Interval {
                    chamber_id: chamber,
                    starts_at: None,
                    ends_at: None,
                    position,
                    certainty: sensor_mappings::Certainty::Recorded,
                    evidence_note: "Installation".into(),
                }],
            },
        )
        .await?;
    }
    let (token_id, token) = api_tokens::issue(actor, "API tests", write, false, false, 30).await?;
    Ok(Catalogue {
        source,
        actor,
        sensor,
        chamber,
        token_id,
        token,
    })
}

fn correction(chamber: i64) -> Value {
    json!({
        "command_id": str::uuid(), "expected_revision": 1,
        "reason": "Correct the sensor placement",
        "intervals": [{"chamber_id": chamber, "ends_at": null,
            "position": 3, "certainty": "confirmed", "evidence_note": "Physical placement checked"}],
    })
}

#[laravel::test]
async fn catalogue_routes_require_a_management_credential(app: Application) {
    for path in [
        "/api/chambers",
        "/api/chambers/1",
        "/api/chambers/1/sensors?at=2026-12-08T10:00:00Z",
        "/api/sensors",
        "/api/sensors/1",
        "/api/sensors/1/mappings",
        "/api/sensors/1/mappings/1",
    ] {
        app.get(path)
            .header("Accept", "application/json")
            .await
            .assert_status(401);
        app.get(path)
            .token("unregistered-home-assistant-ingestion-credential")
            .await
            .assert_status(401);
    }
    app.post("/api/sensors/1/mappings")
        .json(correction(1))
        .await
        .assert_status(401);
}

#[laravel::test]
async fn catalogue_lists_are_paginated_and_keep_archived_locations_accessible(app: Application) -> laravel::Result<()> {
    let c = catalogue(false).await?;
    app.get("/api/chambers")
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("total", 27);
    app.get("/api/chambers?include_archived=true&per_page=2")
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("total", 38)
        .assert_json_path("per_page", 2)
        .assert_json_count_at("data", 2);
    app.get("/api/chambers?include_archived=true&page=2&per_page=2")
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("current_page", 2)
        .assert_json_path("data.0.code", "villarroya-01-01-101");
    app.get(format!("/api/chambers/{}", c.chamber))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("code", "villarroya-01-01-413");
    app.get(format!("/api/sensors?source_id={}&per_page=2", c.source))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("total", 4)
        .assert_json_count_at("data", 2);
    app.get("/api/sensors?source_id=999999")
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("total", 0);
    app.get(format!("/api/sensors/{}", c.sensor))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("data.entity_key", "sensor.temperature_4")
        .assert_json_path("current_mapping_revision", 1);
    app.get("/api/chambers/999999").token(&c.token).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn a_chambers_sensor_api_preserves_all_positions_and_requires_a_valid_instant(
    app: Application,
) -> laravel::Result<()> {
    let c = catalogue(false).await?;
    let path = format!("/api/chambers/{}/sensors", c.chamber);
    app.get(format!("{path}?at=2026-12-08T12:00:00Z"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 4);
    let first = app
        .get(format!("{path}?at=2026-12-08T12:00:00Z&limit=2"))
        .token(&c.token)
        .await;
    first.assert_ok().assert_json_count_at("data", 2);
    let first: Value = first.json();
    let after = first["next_after"].as_i64().unwrap();
    app.get(format!("{path}?at=2026-12-08T12:00:00Z&limit=2&after={after}"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("next_after", Value::Null);
    app.get(format!("{path}?at=2026-12-01T12:00:00Z"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 4)
        .assert_json_path("data.0.starts_at", Value::Null);
    app.get(&path).token(&c.token).await.assert_status(400);
    app.get(format!("{path}?at=invalid"))
        .token(&c.token)
        .await
        .assert_status(400);
    Ok(())
}

#[laravel::test]
async fn read_credentials_cannot_publish_mappings_or_accept_ingestion(app: Application) -> laravel::Result<()> {
    let c = catalogue(false).await?;
    app.post(format!("/api/sensors/{}/mappings", c.sensor))
        .token(&c.token)
        .json(correction(c.chamber))
        .await
        .assert_status(403);
    app.get("/api/ingestion/source")
        .token(&c.token)
        .await
        .assert_status(401);
    app.assert_database_count("sensor_mapping_revisions", 4).await;
    Ok(())
}

#[laravel::test]
async fn mapping_http_writes_keep_actor_history_retries_and_revision_conflicts(
    app: Application,
) -> laravel::Result<()> {
    let c = catalogue(true).await?;
    let path = format!("/api/sensors/{}/mappings", c.sensor);
    let input = correction(c.chamber);
    let response = app.post(&path).token(&c.token).json(input.clone()).await;
    response
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("actor_id", c.actor);
    let receipt: Value = response.json();
    app.post(&path)
        .token(&c.token)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(receipt);
    let mut changed = input.clone();
    changed["reason"] = json!("Different meaning with the same command ID");
    app.post(&path).token(&c.token).json(changed).await.assert_status(409);
    app.post(&path)
        .token(&c.token)
        .json(correction(c.chamber))
        .await
        .assert_status(409);
    app.get(format!("{path}/1"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("intervals.0.certainty", "recorded");
    app.get(format!("{path}/2"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("intervals.0.position", 3);
    app.get(format!("{path}?limit=1"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 2)
        .assert_json_path("next_before", 2);
    app.get(format!("{path}?limit=1&before=2"))
        .token(&c.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 1)
        .assert_json_path("next_before", Value::Null);
    app.assert_database_count("sensor_mapping_revisions", 5).await;
    Ok(())
}

#[laravel::test]
async fn mapping_http_input_rejects_invalid_fields_spoofed_actors_and_overlaps(
    app: Application,
) -> laravel::Result<()> {
    let c = catalogue(true).await?;
    let path = format!("/api/sensors/{}/mappings", c.sensor);
    let mut input = correction(c.chamber);
    input["intervals"][0]["position"] = json!(0);
    app.post(&path)
        .token(&c.token)
        .json(input)
        .await
        .assert_status(422)
        .assert_invalid(&["intervals.0.position"]);
    let mut input = correction(c.chamber);
    input["actor_id"] = json!(c.actor + 1);
    app.post(&path).token(&c.token).json(input).await.assert_status(422);
    let mut input = correction(c.chamber);
    input["intervals"] = json!([input["intervals"][0], input["intervals"][0]]);
    app.post(&path).token(&c.token).json(input).await.assert_status(422);
    app.post("/api/sensors/999999/mappings")
        .token(&c.token)
        .json(correction(c.chamber))
        .await
        .assert_status(404);
    app.assert_database_count("sensor_mapping_revisions", 4).await;
    Ok(())
}

#[laravel::test]
async fn revoked_and_expired_tokens_stop_authenticating_and_only_the_hash_is_stored(
    app: Application,
) -> laravel::Result<()> {
    let c = catalogue(true).await?;
    let digest = db::query!("SELECT token_sha256 FROM api_tokens WHERE id = {c.token_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(digest, c.token);
    assert_eq!(digest.len(), 64);
    api_tokens::revoke(c.token_id).await?;
    app.get("/api/chambers").token(&c.token).await.assert_status(401);
    let (_, expiring) = api_tokens::issue(c.actor, "One day", false, false, false, 1).await?;
    app.get("/api/chambers").token(&expiring).await.assert_ok();
    app.travel(1.days());
    app.get("/api/chambers").token(&expiring).await.assert_status(401);
    Ok(())
}
