use app::actions::api_tokens;
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn credential(catalogue: bool, plans: bool) -> laravel::Result<(i64, String)> {
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Plan operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Plan tests", catalogue, plans, false, 30).await?;
    Ok((actor, token))
}

fn registration() -> Value {
    json!({"command_id": str::uuid(), "code": "curacion", "name": "Curación de jamón", "reason": "Create production plan"})
}

fn publication(revision: i32) -> Value {
    let rules = json!([
        {"metric": "temperature", "mode": "continuous", "permitted_below": "0.5", "permitted_above": "1.25",
            "duration_hours": "2", "window_hours": null},
        {"metric": "humidity", "mode": "cumulative", "permitted_below": "3", "permitted_above": "5",
            "duration_hours": "2.5", "window_hours": "8"},
        {"metric": "temperature", "mode": "cumulative", "permitted_below": "0.5", "permitted_above": "1.25",
            "duration_hours": "4", "window_hours": "12"}
    ]);
    json!({"command_id": str::uuid(), "expected_revision": revision, "title": "Curación estándar", "reason": "Validated production schedule",
    "steps": [
        {"name": "Secado", "duration_days": 14, "temperature_min": "4.123456789012345678901234567890", "temperature_max": "8",
            "humidity_min": "70", "humidity_max": "85", "rules": rules},
        {"name": "Maduración", "duration_days": null, "temperature_min": "12", "temperature_max": "18",
            "humidity_min": "60", "humidity_max": "80", "rules": rules}
    ]})
}

async fn create(app: &Application, token: &str) -> i64 {
    let response = app.post("/api/plans").token(token).json(registration()).await;
    response.assert_ok();
    response.json()["id"].as_i64().unwrap()
}

#[laravel::test]
async fn rename_template_preserves_code_and_published_versions(app: Application) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let (_, reader) = credential(true, false).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}");
    let published = app
        .post(format!("{path}/versions"))
        .token(&token)
        .json(publication(0))
        .await;
    published.assert_ok();
    let mut body =
        json!({"command_id":str::uuid(),"name":"Jamón reserva","expected_revision":0,"reason":"Clarificar plantilla"});
    app.patch(&path)
        .token(&reader)
        .json(body.clone())
        .await
        .assert_status(403);
    let saved = app.patch(&path).token(&token).json(body.clone()).await;
    saved.assert_ok().assert_json_path("name_revision", 1);
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(saved.json());
    body["command_id"] = json!(str::uuid());
    app.patch(&path).token(&token).json(body).await.assert_status(409);
    app.get(&path)
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data.name", "Jamón reserva")
        .assert_json_path("data.code", "curacion")
        .assert_json_path("current_revision", 1)
        .assert_json_path("current_version", published.json());
    app.get(format!("{path}/edits"))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data.0.before_content.name", "Curación de jamón");
    Ok(())
}

#[laravel::test]
async fn plan_creation_is_anonymous_repeatable_and_unique(app: Application) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let input = registration();
    let response = app.post("/api/plans").token(&token).json(input.clone()).await;
    response.assert_ok().assert_json_missing_path("actor_id");
    let original = response.json();
    let id = original["id"].as_i64().unwrap();
    assert!(original.get("command_payload").is_none());
    app.post("/api/plans")
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(original);
    let mut changed = input;
    changed["name"] = json!("Different meaning");
    app.post("/api/plans")
        .token(&token)
        .json(changed)
        .await
        .assert_status(409);
    app.post("/api/plans")
        .token(&token)
        .json(registration())
        .await
        .assert_status(409);
    app.get(format!("/api/plans/{id}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_revision", 0);
    app.get("/api/plans?per_page=1")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("total", 1)
        .assert_json_count_at("data", 1);
    app.get(format!("/api/plans/{id}/versions"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("plans", 1).await;
    Ok(())
}

#[laravel::test]
async fn published_plans_preserve_exact_limits_all_rules_and_final_lot_condition(
    app: Application,
) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}/versions");
    let response = app.post(&path).token(&token).json(publication(0)).await;
    response
        .assert_ok()
        .assert_json_missing_path("actor_id")
        .assert_json_path("revision", 1)
        .assert_json_path("temperature_unit", "°C")
        .assert_json_path("humidity_unit", "%")
        .assert_json_count_at("steps", 2)
        .assert_json_count_at("steps.0.rules", 3)
        .assert_json_path("steps.0.duration_days", 14)
        .assert_json_path("steps.0.end_condition", "duration_elapsed")
        .assert_json_path("steps.1.duration_days", Value::Null)
        .assert_json_path("steps.1.end_condition", "lot_finished")
        .assert_json_path("steps.0.temperature_min", "4.123456789012345678901234567890")
        .assert_json_path("steps.0.rules.1.mode", "cumulative")
        .assert_json_path("steps.0.rules.1.window_hours", "8");
    assert!(response.json()["published_at"].is_string());
    app.get(format!("{path}/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    app.get(format!("/api/plans/{id}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_revision", 1);
    app.assert_database_count("plan_steps", 2).await;
    app.assert_database_count("plan_deviation_rules", 6).await;
    db::query!("SET CONSTRAINTS plan_version_published IMMEDIATE")
        .unprepared()
        .await?;
    Ok(())
}

#[laravel::test]
async fn eight_hour_defaults_can_be_replaced_by_explicit_rules_without_changing_previous_versions(
    app: Application,
) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}/versions");
    let mut input = publication(0);
    for step in input["steps"].as_array_mut().unwrap() {
        step.as_object_mut().unwrap().remove("rules");
    }
    let original = app.post(&path).token(&token).json(input).await;
    original.assert_ok();
    for step in original.json()["steps"].as_array().unwrap() {
        let rules = step["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 2);
        for metric in ["temperature", "humidity"] {
            let rule = rules.iter().find(|rule| rule["metric"] == metric).unwrap();
            assert_eq!(rule["mode"], "continuous");
            assert_eq!(rule["duration_hours"], "8");
            assert_eq!(rule["permitted_below"], "0");
            assert_eq!(rule["permitted_above"], "0");
        }
    }
    app.post(&path)
        .token(&token)
        .json(publication(1))
        .await
        .assert_ok()
        .assert_json_path("steps.0.rules.0.duration_hours", "2")
        .assert_json_path("steps.0.rules.1.mode", "cumulative")
        .assert_json_path("steps.0.rules.1.duration_hours", "2.5")
        .assert_json_path("steps.0.rules.1.window_hours", "8");
    app.get(format!("{path}/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_exact_json(original.json());
    Ok(())
}

#[laravel::test]
async fn publication_retries_and_corrections_preserve_predecessors_and_history(
    app: Application,
) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}/versions");
    let first = publication(0);
    let original = app.post(&path).token(&token).json(first.clone()).await;
    original.assert_ok();
    let mut next = publication(1);
    next["steps"][0]["duration_days"] = json!(21);
    let second = app.post(&path).token(&token).json(next).await;
    second
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("previous_id", original.json()["id"].clone());
    app.post(&path)
        .token(&token)
        .json(first.clone())
        .await
        .assert_ok()
        .assert_exact_json(original.json());
    app.post(&path)
        .token(&token)
        .json(publication(1))
        .await
        .assert_status(409);
    let mut changed = first;
    changed["reason"] = json!("Reuse command with a different reason");
    app.post(&path).token(&token).json(changed).await.assert_status(409);
    app.get(format!("{path}/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("steps.0.duration_days", 14);
    app.get(format!("{path}?limit=1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("next_before", 2)
        .assert_json_path("data.0.revision", 2);
    app.get(format!("{path}?limit=1&before=2"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("next_before", Value::Null)
        .assert_json_path("data.0.revision", 1);
    app.assert_database_count("plan_versions", 2).await;
    app.assert_database_count("plan_steps", 4).await;
    Ok(())
}

#[laravel::test]
async fn plan_permissions_are_separate_from_sensor_permissions_and_identity_is_not_spoofable(
    app: Application,
) -> laravel::Result<()> {
    let (_, catalogue) = credential(true, false).await?;
    app.post("/api/plans")
        .token(&catalogue)
        .json(registration())
        .await
        .assert_status(403);
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}/versions");
    app.post(&path)
        .token(&catalogue)
        .json(publication(0))
        .await
        .assert_status(403);
    app.post("/api/sensors")
        .token(&token)
        .json(json!({"command_id": str::uuid(), "source_id": 1,
        "entity_key": "sensor.test", "metric": "temperature", "name": "Sensor", "reason": "Test"}))
        .await
        .assert_status(403);
    let mut input = publication(0);
    input["actor_id"] = json!(99999);
    app.post(&path).token(&token).json(input).await.assert_status(422);
    for path in [
        "/api/plans".to_owned(),
        format!("/api/plans/{id}"),
        path.clone(),
        format!("{path}/1"),
    ] {
        app.get(path)
            .header("Accept", "application/json")
            .await
            .assert_status(401);
    }
    app.post("/api/plans").json(registration()).await.assert_status(401);
    app.post(&path).json(publication(0)).await.assert_status(401);
    app.get("/api/plans").token(&catalogue).await.assert_ok();
    app.assert_database_count("plan_versions", 0).await;
    Ok(())
}

#[laravel::test]
async fn invalid_stage_and_deviation_definitions_cannot_publish_partial_plans(app: Application) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let path = format!("/api/plans/{id}/versions");
    for (pointer, value, field) in [
        ("/steps/0/duration_days", Value::Null, "steps.0.duration_days"),
        ("/steps/1/duration_days", json!(10), "steps.1.duration_days"),
        ("/steps/0/temperature_max", json!("1"), "steps.0.temperature_max"),
        ("/steps/0/temperature_min", json!("NaN"), "steps.0.temperature_min"),
        (
            "/steps/0/temperature_min",
            json!("1e999999999"),
            "steps.0.temperature_min",
        ),
        ("/steps/0/humidity_min", json!("-1"), "steps.0.humidity_min"),
        ("/steps/0/humidity_max", json!("101"), "steps.0.humidity_max"),
        (
            "/steps/0/rules/0/permitted_below",
            json!("-0.1"),
            "steps.0.rules.0.permitted_below",
        ),
        (
            "/steps/0/rules/0/duration_hours",
            json!("0"),
            "steps.0.rules.0.duration_hours",
        ),
        (
            "/steps/0/rules/0/window_hours",
            json!("8"),
            "steps.0.rules.0.window_hours",
        ),
        (
            "/steps/0/rules/1/window_hours",
            json!("1"),
            "steps.0.rules.1.window_hours",
        ),
        (
            "/steps/0/rules/1/window_hours",
            Value::Null,
            "steps.0.rules.1.window_hours",
        ),
        ("/steps/0/rules/1/metric", json!("temperature"), "steps.0.rules"),
    ] {
        let mut input = publication(0);
        *input.pointer_mut(pointer).unwrap() = value;
        app.post(&path)
            .token(&token)
            .json(input)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    let mut input = publication(0);
    input["steps"] = json!([]);
    app.post(&path)
        .token(&token)
        .json(input)
        .await
        .assert_invalid(&["steps"]);
    let mut input = publication(0);
    input["steps"][0]["unexpected"] = json!(true);
    app.post(&path).token(&token).json(input).await.assert_status(422);
    app.assert_database_count("plan_versions", 0).await;
    app.assert_database_count("plan_steps", 0).await;
    app.assert_database_count("plan_deviation_rules", 0).await;
    Ok(())
}

#[laravel::test]
async fn a_single_final_stage_is_valid_and_versions_are_scoped_to_their_plan(app: Application) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let mut input = publication(0);
    input["steps"] = json!([input["steps"][1]]);
    app.post(format!("/api/plans/{id}/versions"))
        .token(&token)
        .json(input)
        .await
        .assert_ok()
        .assert_json_count_at("steps", 1)
        .assert_json_path("steps.0.end_condition", "lot_finished");
    let mut other = registration();
    other["code"] = json!("other");
    let other = app.post("/api/plans").token(&token).json(other).await;
    other.assert_ok();
    let other = other.json()["id"].as_i64().unwrap();
    app.get(format!("/api/plans/{other}/versions/1"))
        .token(&token)
        .await
        .assert_status(404);
    app.get("/api/plans/999999").token(&token).await.assert_status(404);
    app.get(format!("/api/plans/{id}/versions/999"))
        .token(&token)
        .await
        .assert_status(404);
    app.post("/api/plans/999999/versions")
        .token(&token)
        .json(publication(0))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn published_versions_and_children_are_immutable_at_the_database_boundary(
    app: Application,
) -> laravel::Result<()> {
    let (_, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    app.post(format!("/api/plans/{id}/versions"))
        .token(&token)
        .json(publication(0))
        .await
        .assert_ok();
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE plan_versions SET title = 'Rewritten'")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE plan_steps SET temperature_min = 0").update().await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("DELETE FROM plan_deviation_rules").delete().await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("INSERT INTO plan_steps(version_id, position, name, duration_days, temperature_min, temperature_max,
            humidity_min, humidity_max, rule_count) SELECT id, 3, 'Extra stage', NULL, 1, 2, 60, 80, 2 FROM plan_versions")
            .insert().await?;
        Ok(())
    }).await;
    assert!(mutation.is_err());
    app.get(format!("/api/plans/{id}/versions/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("steps", 2)
        .assert_json_path("title", "Curación estándar");
    Ok(())
}

#[laravel::test]
async fn unfinished_publications_cannot_commit_and_archived_plans_reject_new_versions(
    app: Application,
) -> laravel::Result<()> {
    let (actor, token) = credential(false, true).await?;
    let id = create(&app, &token).await;
    let command = str::uuid();
    let incomplete: laravel::Result<()> = db::transaction(async |_| {
        db::query!("INSERT INTO plan_versions(plan_id, revision, command_id, command_payload, actor_id, recorded_at,
            reason, title, temperature_unit, humidity_unit, step_count)
            VALUES ({id}, 1, {command}, '{{}}'::jsonb, {actor}, CURRENT_TIMESTAMP, 'Incomplete', 'Invalid', '°C', '%', 1)")
            .insert().await?;
        db::query!("SET CONSTRAINTS plan_version_published IMMEDIATE").unprepared().await?;
        Ok(())
    }).await;
    assert!(incomplete.is_err());
    let input = publication(0);
    let path = format!("/api/plans/{id}/versions");
    let published = app.post(&path).token(&token).json(input.clone()).await;
    published.assert_ok();
    db::query!("UPDATE plans SET archived_at = CURRENT_TIMESTAMP WHERE id = {id}")
        .update()
        .await?;
    app.get(format!("{path}/1")).token(&token).await.assert_ok();
    app.post(&path)
        .token(&token)
        .json(publication(1))
        .await
        .assert_status(409);
    app.post(&path)
        .token(&token)
        .json(input)
        .await
        .assert_ok()
        .assert_exact_json(published.json());
    app.get("/api/plans")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("total", 0);
    app.get("/api/plans?include_archived=true")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("total", 1);
    app.assert_database_count("plan_versions", 1).await;
    Ok(())
}
