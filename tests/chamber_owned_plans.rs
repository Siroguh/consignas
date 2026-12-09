use app::actions::{api_tokens, chamber_plans, deviation_context};
use laravel::{db, str, testing::prelude::*, time::Timestamp};
use serde_json::Value;

fn definition() -> Value {
    json!({"command_id":str::uuid(),"expected_revision":0,"title":"Versión 1","reason":"Definición inicial","steps":[
        {"name":"Paso 1","duration_days":2,"temperature_min":"1","temperature_max":"3","humidity_min":"80","humidity_max":"100"},
        {"name":"Paso 2","duration_days":null,"temperature_min":"10","temperature_max":"12","humidity_min":"70","humidity_max":"75"}
    ]})
}

async fn setup(app: &Application) -> laravel::Result<(String, i64, i64, i64)> {
    app.travel_to("2026-12-09T08:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','Plan operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Plan tests", false, true, true, 30).await?;
    let source = app
        .post("/api/plans")
        .token(&token)
        .json(json!({"command_id":str::uuid(),"code":"template","name":"Initial","reason":"Initial"}))
        .await;
    source.assert_ok();
    let source = source.json()["id"].as_i64().unwrap();
    app.post(format!("/api/plans/{source}/versions"))
        .token(&token)
        .json(definition())
        .await
        .assert_ok();
    let chambers =
        db::query!("SELECT id FROM chambers WHERE kind='chamber' AND archived_at IS NULL ORDER BY id LIMIT 2")
            .select_as::<i64>()
            .await?;
    Ok((token, source, chambers[0], chambers[1]))
}

async fn copy(app: &Application, token: &str, source: i64, chamber: i64) -> Value {
    let body = json!({"command_id":str::uuid(),"source_plan_id":source,"reason":"Independent initial copy"});
    let response = app
        .post(format!("/api/chambers/{chamber}/plan"))
        .token(token)
        .json(body.clone())
        .await;
    response.assert_ok();
    app.post(format!("/api/chambers/{chamber}/plan"))
        .token(token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    response.json()
}

fn edit(version: &Value, min: &str) -> Value {
    let mut body = definition();
    body["expected_revision"] = version["revision"].clone();
    body["expected_edit_revision"] = version["edit_revision"].clone();
    body["steps"][1]["temperature_min"] = json!(min);
    body
}

#[laravel::test]
async fn independent_copies_activate_and_unused_edits_do_not_change_other_chambers(
    app: Application,
) -> laravel::Result<()> {
    let (token, source, a, b) = setup(&app).await?;
    let first = copy(&app, &token, source, a).await;
    let other = copy(&app, &token, source, b).await;
    assert_ne!(first["plan_id"], other["plan_id"]);
    let plan = first["plan_id"].as_i64().unwrap();
    app.get(format!("/api/chambers/{a}/plan"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.id", first["id"].clone());
    let body = edit(&first, "11");
    let changed = app
        .patch(format!("/api/plans/{plan}"))
        .token(&token)
        .json(body.clone())
        .await;
    changed
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("edit_revision", 1)
        .assert_json_path("steps.1.temperature_min", "11");
    app.patch(format!("/api/plans/{plan}"))
        .token(&token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(changed.json());
    app.patch(format!("/api/plans/{plan}"))
        .token(&token)
        .json(edit(&first, "12"))
        .await
        .assert_status(409);
    app.get(format!("/api/chambers/{b}/plan"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.steps.1.temperature_min", "10");
    app.post(format!("/api/chambers/{a}/plan-revisions"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Old calendar","intervals":[]}))
        .await
        .assert_status(422);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn used_versions_change_at_publication_instant_preserving_age_and_previous_evidence(
    app: Application,
) -> laravel::Result<()> {
    let (token, source, a, b) = setup(&app).await?;
    let first = copy(&app, &token, source, a).await;
    let other = copy(&app, &token, source, b).await;
    let plan = first["plan_id"].as_i64().unwrap();
    app.travel_to("2026-12-09T09:00:00Z".parse::<Timestamp>()?);
    let reception=app.post("/api/lots").token(&token).json(json!({"command_id":str::uuid(),"code":"LOT","created_on":"2026-12-01","quantity":"10","unit":"pieces","chamber_id":a,"occurred_on":"2026-12-09","reason":"Entry"})).await;
    reception.assert_ok();
    app.get(format!("/api/chambers/{a}/setpoint"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("state.nominal.temperature_min", "10");
    app.patch(format!("/api/plans/{plan}/versions/1"))
        .token(&token)
        .json(edit(&first, "11"))
        .await
        .assert_status(409);
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
    let response = app
        .patch(format!("/api/plans/{plan}"))
        .token(&token)
        .json(edit(&first, "11"))
        .await;
    response.assert_ok().assert_json_path("revision", 2);
    let next = response.json()["id"].as_i64().unwrap();
    app.get(format!("/api/chambers/{a}/setpoint"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("state.plan_version_id", next)
        .assert_json_path("state.nominal.temperature_min", "11")
        .assert_json_path("state.reference_created_on", "2026-12-01");
    app.get(format!("/api/plans/{plan}/versions/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("steps.1.temperature_min", "10");
    for (time, version) in [
        ("2026-12-09T11:59:59Z", first["id"].as_i64().unwrap()),
        ("2026-12-09T12:00:00Z", next),
    ] {
        assert_eq!(
            chamber_plans::resolve_at(a, None, time.parse()?).await?.plan_version_id,
            Some(version)
        );
    }
    let context = deviation_context::build(a, "2026-12-09T13:00:00Z".parse()?).await?;
    let context = serde_json::to_value(context)?;
    let streams = context["streams"].as_object().unwrap();
    assert!(streams.values().any(|s| {
        s["rule"]["minimum"] == "10"
            && s["intervals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["to"] == "2026-12-09T12:00:00Z")
    }));
    assert!(
        streams
            .values()
            .any(|s| s["rule"]["minimum"] == "11" && s["intervals"][0]["from"] == "2026-12-09T12:00:00Z")
    );
    let portion=db::query!("SELECT id FROM lot_portions WHERE chamber_id={a} AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=lot_portions.id)").scalar::<i64>().await?.unwrap();
    app.post(format!("/api/lot-portions/{portion}/movements")).token(&token).json(json!({"command_id":str::uuid(),"quantity":"10","destination_id":b,"occurred_on":"2026-12-09","reason":"Move"})).await.assert_ok();
    app.get(format!("/api/chambers/{b}/setpoint"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("state.plan_version_id", other["id"].clone())
        .assert_json_path("state.nominal.temperature_min", "10")
        .assert_json_path("state.reference_created_on", "2026-12-01");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn plan_edits_validate_permissions_and_rollback_invalid_content(app: Application) -> laravel::Result<()> {
    let (token, source, a, _) = setup(&app).await?;
    let first = copy(&app, &token, source, a).await;
    let plan = first["plan_id"].as_i64().unwrap();
    let path = format!("/api/plans/{plan}/versions/1");
    let mut body = edit(&first, "11");
    app.patch(&path).json(body.clone()).await.assert_status(401);
    let actor = db::query!("SELECT actor_id FROM plans WHERE id={plan}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let (_, reader) = api_tokens::issue(actor, "Read only", false, false, false, 30).await?;
    app.patch(&path)
        .token(&reader)
        .json(body.clone())
        .await
        .assert_status(403);
    body["steps"][1]["humidity_max"] = json!("101");
    app.patch(&path)
        .token(&token)
        .json(body)
        .await
        .assert_invalid(&["steps.1.humidity_max"]);
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("edit_revision", 0)
        .assert_json_path("steps.1.humidity_max", "75");
    app.patch(&path)
        .token(&token)
        .json(edit(&first, "11"))
        .await
        .assert_ok()
        .assert_json_path("edit_revision", 1);
    let incomplete: laravel::Result<()> = db::transaction(async |_| {
        let version = first["id"].as_i64().unwrap();
        db::query!("UPDATE plan_versions SET editing=true WHERE id={version}")
            .update()
            .await?;
        db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
        Ok(())
    })
    .await;
    assert!(incomplete.is_err());
    Ok(())
}
