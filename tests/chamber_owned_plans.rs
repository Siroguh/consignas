#[path = "support/rules.rs"]
mod rules;
#[path = "support/stock.rs"]
mod stock;
use app::actions::{api_tokens, chamber_plans, deviation_context};
use laravel::{db, str, testing::prelude::*, time::Timestamp};
use serde_json::Value;

fn definition() -> Value {
    json!({"command_id":str::uuid(),"expected_revision":0,"title":"Versión 1","reason":"Definición inicial","steps":[
        {"name":"Paso 1","duration_days":2,"temperature_min":"1","temperature_max":"3","humidity_min":"80","humidity_max":"100","rules":rules::continuous("8")},
        {"name":"Paso 2","duration_days":null,"temperature_min":"10","temperature_max":"12","humidity_min":"70","humidity_max":"75","rules":rules::continuous("8")}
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
        db::query!("SELECT id FROM chambers WHERE kind='chamber' AND code <> 'villarroya-01-01-102' AND archived_at IS NULL ORDER BY id LIMIT 2")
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
    body["steps"][1]["temperature_min"] = json!(min);
    body
}

async fn place_lot(source_plan: i64, chamber: i64, code: &str) -> laravel::Result<()> {
    let actor = db::query!("SELECT actor_id FROM plans WHERE id={source_plan}")
        .scalar::<i64>()
        .await?
        .unwrap();
    stock::place(actor, chamber, code, "10", "2026-12-01".parse()?, "2026-12-09".parse()?).await?;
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
        .post(format!("/api/plans/{plan}/versions"))
        .token(&token)
        .json(body.clone())
        .await;
    changed
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("steps.1.temperature_min", "11");
    app.post(format!("/api/plans/{plan}/versions"))
        .token(&token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(changed.json());
    app.post(format!("/api/plans/{plan}/versions"))
        .token(&token)
        .json(edit(&first, "12"))
        .await
        .assert_status(409);
    app.get(format!("/api/chambers/{b}/plan"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("current_version.steps.1.temperature_min", "10");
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
    place_lot(source, a, "LOT").await?;
    app.get(format!("/api/chambers/{a}/setpoint"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("state.nominal.temperature_min", "10");
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
    let response = app
        .post(format!("/api/plans/{plan}/versions"))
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
            chamber_plans::resolve_at(a, time.parse()?).await?.plan_version_id,
            Some(version)
        );
    }
    app.travel_to("2026-12-09T13:00:00Z".parse::<Timestamp>()?);
    let context = deviation_context::build(a, laravel::now().timestamp()).await?;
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
        chamber_plans::resolve_at(chamber, "2026-12-09T08:00:00.123455Z".parse()?)
            .await?
            .plan_version_id,
        None
    );
    assert_eq!(
        chamber_plans::resolve_at(chamber, "2026-12-09T08:00:00.123456Z".parse()?)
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
    created.assert_ok().assert_json_path("revision", 1);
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
        .post(format!("/api/plans/{plan}/versions"))
        .token(&token)
        .json(edit(&first, "11"))
        .await;
    edited.assert_ok().assert_json_path("revision", 2);
    let mut next = definition();
    next["expected_revision"] = json!(1);
    let path = format!("/api/plans/{plan}/versions");
    app.post(&path)
        .token(&token)
        .json(next.clone())
        .await
        .assert_status(409);
    next["expected_revision"] = json!(2);
    let published = app.post(&path).token(&token).json(next.clone()).await;
    published.assert_ok().assert_json_path("revision", 3);
    app.post(&path)
        .token(&token)
        .json(next)
        .await
        .assert_ok()
        .assert_exact_json(published.json());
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
