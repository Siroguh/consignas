use app::actions::{api_tokens, chamber_plans, deviation_context, production};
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

async fn receive_legacy(source_plan: i64, chamber: i64, code: &str) -> laravel::Result<()> {
    let actor = db::query!("SELECT actor_id FROM plans WHERE id={source_plan}")
        .scalar::<i64>()
        .await?
        .unwrap();
    production::receive(
        actor,
        &production::Reception {
            command_id: str::uuid(),
            code: code.into(),
            created_on: "2026-12-01".parse()?,
            quantity: "10".into(),
            unit: "pieces".into(),
            chamber_id: chamber,
            occurred_on: "2026-12-09".parse()?,
            reason: "Legacy lot fixture".into(),
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn independent_copies_activate_and_changes_publish_new_versions_without_changing_other_chambers(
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
        .assert_json_path("revision", 2)
        .assert_json_path("edit_revision", 0)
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
    receive_legacy(source, a, "LOT").await?;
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
        .assert_status(409);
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

#[laravel::test]
async fn obsolete_in_place_intent_requires_reloading_the_versioned_publication(
    app: Application,
) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let opened = copy(&app, &token, source, chamber).await;
    assert_eq!(opened["editable"], false);
    let plan = opened["plan_id"].as_i64().unwrap();
    let path = format!("/api/plans/{plan}");
    let mut body = edit(&opened, "11");
    body["expected_editable"] = json!(true);

    app.travel_to("2026-12-09T09:00:00Z".parse::<Timestamp>()?);
    receive_legacy(source, chamber, "FIRST-USE").await?;
    let reloaded = app.get(format!("{path}/versions/1")).token(&token).await;
    reloaded.assert_ok().assert_json_path("editable", false);
    assert_eq!(reloaded.json()["revision"], opened["revision"]);
    assert_eq!(reloaded.json()["edit_revision"], opened["edit_revision"]);
    assert!(reloaded.json()["used_at"].is_string());

    for endpoint in [path.clone(), format!("{path}/versions/1")] {
        app.patch(endpoint)
            .token(&token)
            .json(body.clone())
            .await
            .assert_status(409);
    }
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_revision", 1)
        .assert_json_path("current_version.steps.1.temperature_min", "10");
    app.assert_database_count("chamber_plan_revisions", 1).await;
    app.assert_database_count("plan_edits", 1).await;

    body["expected_editable"] = reloaded.json()["editable"].clone();
    app.travel_to("2026-12-09T10:00:00Z".parse::<Timestamp>()?);
    let published = app.patch(&path).token(&token).json(body.clone()).await;
    published
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("steps.1.temperature_min", "11");
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(published.json());
    let mut changed_intent = body.clone();
    changed_intent["expected_editable"] = json!(true);
    app.patch(&path)
        .token(&token)
        .json(changed_intent)
        .await
        .assert_status(409);
    body.as_object_mut().unwrap().remove("expected_editable");
    app.patch(&path).token(&token).json(body).await.assert_status(409);
    app.get(format!("{path}/versions/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("steps.1.temperature_min", "10");
    app.assert_database_count("chamber_plan_revisions", 2).await;
    app.assert_database_count("plan_edits", 2).await;
    Ok(())
}

#[laravel::test]
async fn published_versions_never_allow_in_place_edits_and_replacement_receipts_replay_after_first_use(
    app: Application,
) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let opened = copy(&app, &token, source, chamber).await;
    let plan = opened["plan_id"].as_i64().unwrap();
    let path = format!("/api/plans/{plan}/versions/1");
    let mut body = edit(&opened, "11");
    body["expected_editable"] = json!(false);
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["expected_editable"] = json!(true);
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["expected_editable"] = json!(false);
    let update_path = format!("/api/plans/{plan}");
    let edited = app.patch(&update_path).token(&token).json(body.clone()).await;
    edited
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("edit_revision", 0);

    app.travel_to("2026-12-09T09:00:00Z".parse::<Timestamp>()?);
    receive_legacy(source, chamber, "USE-AFTER-EDIT").await?;
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("editable", false);
    app.patch(&update_path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(edited.json());
    body["expected_editable"] = json!(true);
    app.patch(&path).token(&token).json(body).await.assert_status(409);
    app.assert_database_count("chamber_plan_revisions", 2).await;
    app.assert_database_count("plan_edits", 2).await;
    Ok(())
}

#[laravel::test]
async fn legacy_assignment_cannot_share_a_chamber_owned_version(app: Application) -> laravel::Result<()> {
    let (token, source, a, b) = setup(&app).await?;
    let owned = copy(&app, &token, source, a).await;
    app.post(format!("/api/chambers/{b}/plan-revisions"))
        .token(&token)
        .json(
            json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Attempt to share",
            "intervals":[{"plan_version_id":owned["id"],"starts_on":"2026-12-09","ends_on":null}]}),
        )
        .await
        .assert_invalid(&["intervals"]);
    app.get(format!("/api/chambers/{b}/plan"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("status", "unassigned");
    let actor = db::query!("SELECT actor_id FROM plans WHERE id={source}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let version = owned["id"].as_i64().unwrap();
    let command = str::uuid();
    let crossed: laravel::Result<()> = db::transaction(async |_| {
        let revision = db::query!("INSERT INTO chamber_plan_revisions(chamber_id,revision,command_id,command_payload,actor_id,recorded_at,reason,calendar_policy,timezone,origin_day,interval_count)
            VALUES({b},1,{command},'{{}}'::jsonb,{actor},CURRENT_TIMESTAMP,'Crossed','production-days-v1','Europe/Madrid',1,1) RETURNING id")
            .insert_returning_id().await?.unwrap();
        db::query!("INSERT INTO chamber_plan_intervals(revision_id,plan_version_id,starts_on) VALUES({revision},{version},DATE '2026-12-09')")
            .insert().await?;
        Ok(())
    }).await;
    assert!(crossed.is_err());
    app.assert_database_count("chamber_plan_revisions", 1).await;
    Ok(())
}

#[laravel::test]
async fn historical_chamber_read_uses_the_resolved_versions_plan_after_independent_copy(
    app: Application,
) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let source_version = db::query!("SELECT id FROM plan_versions WHERE plan_id={source}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let legacy = json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Historical template assignment",
        "intervals":[{"plan_version_id":source_version,"starts_on":"2026-12-01","ends_on":null}]});
    let previous = app
        .post(format!("/api/chambers/{chamber}/plan-revisions"))
        .token(&token)
        .json(legacy.clone())
        .await;
    previous.assert_ok();
    let owned = copy(&app, &token, source, chamber).await;
    app.get(format!("/api/chambers/{chamber}/plan?at=2026-12-08T12:00:00Z"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("plan.id", owned["plan_id"].clone())
        .assert_json_path("current_version.plan_id", source)
        .assert_json_path("current_version.id", source_version)
        .assert_json_path("current_version.editable", false);
    let historical = app.get(format!("/api/plans/{source}/versions/1")).token(&token).await;
    historical.assert_ok();
    app.patch(format!("/api/plans/{source}/versions/1"))
        .token(&token)
        .json(edit(&historical.json(), "11"))
        .await
        .assert_status(409);
    app.patch(format!("/api/plans/{source}"))
        .token(&token)
        .json(edit(&historical.json(), "11"))
        .await
        .assert_ok()
        .assert_json_path("revision", 2);
    app.get(format!("/api/chambers/{chamber}/plan?at=2026-12-08T12:00:00Z"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.steps.1.temperature_min", "10");
    app.post(format!("/api/chambers/{chamber}/plan-revisions"))
        .token(&token)
        .json(legacy)
        .await
        .assert_ok()
        .assert_exact_json(previous.json());
    app.get(format!("/api/chambers/{chamber}/plan"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.id", owned["id"].clone());
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn publication_and_activation_share_one_microsecond_instant(app: Application) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    app.travel_to("2026-12-09T08:00:00.123456789Z".parse::<Timestamp>()?);
    let first = copy(&app, &token, source, chamber).await;
    let version = first["id"].as_i64().unwrap();
    let equal = db::query!(
        "SELECT v.published_at=i.starts_at AND v.recorded_at=i.starts_at AND r.sealed_at=i.starts_at
        FROM plan_versions v JOIN chamber_plan_intervals i ON i.plan_version_id=v.id
        JOIN chamber_plan_revisions r ON r.id=i.revision_id WHERE v.id={version}"
    )
    .scalar::<bool>()
    .await?
    .unwrap();
    assert!(equal);
    assert_eq!(
        chamber_plans::resolve_at(chamber, None, "2026-12-09T08:00:00.123455Z".parse()?)
            .await?
            .plan_version_id,
        None
    );
    assert_eq!(
        chamber_plans::resolve_at(chamber, None, "2026-12-09T08:00:00.123456Z".parse()?)
            .await?
            .plan_version_id,
        Some(version)
    );
    Ok(())
}

#[laravel::test]
async fn owned_plan_identity_never_collides_with_template_or_chamber_codes(app: Application) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let code = db::query!("SELECT code FROM chambers WHERE id={chamber}")
        .scalar::<String>()
        .await?
        .unwrap();
    for code in [code, format!("chamber:{chamber}")] {
        app.post("/api/plans")
            .token(&token)
            .json(json!({"command_id":str::uuid(),"code":code,"name":"A template","reason":"Code collision"}))
            .await
            .assert_ok();
    }
    let owned = copy(&app, &token, source, chamber).await;
    assert_ne!(owned["plan_id"], source);
    app.assert_database_count("plans", 4).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn new_owned_plan_creation_is_authorized_atomic_and_repeatable(app: Application) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let path = format!("/api/chambers/{chamber}/plan");
    let mut body = definition();
    body.as_object_mut().unwrap().remove("expected_revision");
    app.post(&path).json(body.clone()).await.assert_status(401);
    let actor = db::query!("SELECT actor_id FROM plans WHERE id={source}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let (_, reader) = api_tokens::issue(actor, "Read", false, false, false, 30).await?;
    app.post(&path)
        .token(&reader)
        .json(body.clone())
        .await
        .assert_status(403);
    let mut invalid = body.clone();
    invalid["steps"][0]["humidity_max"] = json!("101");
    app.post(&path)
        .token(&token)
        .json(invalid)
        .await
        .assert_invalid(&["steps.0.humidity_max"]);
    let mut mixed = body.clone();
    mixed["source_plan_id"] = json!(source);
    app.post(&path)
        .token(&token)
        .json(mixed)
        .await
        .assert_invalid(&["source_plan_id"]);
    app.assert_database_count("plans", 1).await;
    app.assert_database_count("chamber_plan_revisions", 0).await;
    let created = app.post(&path).token(&token).json(body.clone()).await;
    created
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("editable", false);
    app.post(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(created.json());
    body["command_id"] = json!(str::uuid());
    app.post(&path).token(&token).json(body).await.assert_status(409);
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.id", created.json()["id"].clone());
    app.assert_database_count("plans", 2).await;
    app.assert_database_count("chamber_plan_revisions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn publishing_requires_the_current_immutable_base_revision(app: Application) -> laravel::Result<()> {
    let (token, source, chamber, _) = setup(&app).await?;
    let first = copy(&app, &token, source, chamber).await;
    let plan = first["plan_id"].as_i64().unwrap();
    let edited = app
        .patch(format!("/api/plans/{plan}"))
        .token(&token)
        .json(edit(&first, "11"))
        .await;
    edited
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("edit_revision", 0);
    let mut next = definition();
    next["expected_revision"] = json!(1);
    let path = format!("/api/plans/{plan}/versions");
    app.post(&path)
        .token(&token)
        .json(next.clone())
        .await
        .assert_status(409);
    next["expected_edit_revision"] = json!(0);
    app.post(&path)
        .token(&token)
        .json(next.clone())
        .await
        .assert_status(409);
    next["expected_revision"] = json!(2);
    next["expected_edit_revision"] = json!(0);
    let published = app.post(&path).token(&token).json(next.clone()).await;
    published.assert_ok().assert_json_path("revision", 3);
    app.post(&path)
        .token(&token)
        .json(next)
        .await
        .assert_ok()
        .assert_exact_json(published.json());
    app.get(format!("{path}/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("editable", false);
    app.patch(format!("{path}/1"))
        .token(&token)
        .json(edit(&edited.json(), "12"))
        .await
        .assert_status(409);
    let old = first["id"].as_i64().unwrap();
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE plan_versions SET editing=true WHERE id={old}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    Ok(())
}
