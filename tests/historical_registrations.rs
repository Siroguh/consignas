use app::actions::{api_tokens, chamber_control, deviation_context, lot_intakes};
use laravel::{db, str, testing::prelude::*, time::Timestamp};
use serde_json::{Value, json};

async fn setup(app: &Application) -> laravel::Result<(String, i64, i64, i64)> {
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','Historical operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "History", true, true, true, 30).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-407'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let next = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((token, actor, destination, next))
}

fn document(destination: i64) -> Value {
    json!({"code":"HISTORICAL","quantity":"100","received_on":"2026-11-12","destination_id":destination,
        "current_confirmed":true,"movements":[],"gaps":[],"pending":null})
}

async fn save(app: &Application, token: &str, document: Value) -> i64 {
    app.post("/api/lot-registrations")
        .token(token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,
        "reason":"Known records","document":document}))
        .await
        .assert_ok()
        .json()["registration_id"]
        .as_i64()
        .unwrap()
}

#[laravel::test]
async fn partial_records_preserve_unknowns_revision_history_and_retries_without_occupancy(
    app: Application,
) -> laravel::Result<()> {
    let (token, actor, _, _) = setup(&app).await?;
    let input = json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Save known code only","document":{"code":"PARTIAL"}});
    app.post("/api/lot-registrations")
        .json(input.clone())
        .await
        .assert_unauthorized();
    let (_, reader) = api_tokens::issue(actor, "Read", false, false, false, 30).await?;
    app.post("/api/lot-registrations")
        .token(&reader)
        .json(input.clone())
        .await
        .assert_forbidden();
    let first = app
        .post("/api/lot-registrations")
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .json();
    let id = first["registration_id"].as_i64().unwrap();
    assert!(first["content"]["quantity"].is_null());
    assert!(first["content"]["received_on"].is_null());
    assert_eq!(
        first,
        app.post("/api/lot-registrations")
            .token(&token)
            .json(input.clone())
            .await
            .assert_ok()
            .json()
    );
    let mut changed = input.clone();
    changed["document"]["quantity"] = json!("50");
    app.post("/api/lot-registrations")
        .token(&token)
        .json(changed.clone())
        .await
        .assert_status(409);
    changed["command_id"] = json!(str::uuid());
    changed["expected_revision"] = json!(1);
    app.patch(format!("/api/lot-registrations/{id}"))
        .token(&token)
        .json(changed)
        .await
        .assert_ok()
        .assert_json_path("revision", 2);
    app.get(format!("/api/lot-registrations/{id}/revisions"))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.post(format!("/api/lot-registrations/{id}/publication"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":2,"reason":"Not ready"}))
        .await
        .assert_status(422);
    assert_eq!(db::query!("SELECT count(*) FROM lots").scalar::<i64>().await?, Some(0));
    assert_eq!(
        db::query!("SELECT count(*) FROM chamber_setpoint_history")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn historical_route_publishes_all_branches_atomically_and_retries_the_original_receipt(
    app: Application,
) -> laravel::Result<()> {
    let (token, _, destination, next) = setup(&app).await?;
    let terminal = db::query!("SELECT id FROM chambers WHERE kind='terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let mut draft = document(destination);
    draft["movements"] = json!([
        {"input":"intake","quantity":"40","destination_id":next,"occurred_on":"2026-12-01"},
        {"input":"1:remainder","quantity":"10","destination_id":terminal,"occurred_on":"2026-12-03"}
    ]);
    let id = save(&app, &token, draft).await;
    let input = json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Publish confirmed distribution"});
    let result = app
        .post(format!("/api/lot-registrations/{id}/publication"))
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .json();
    let lot = result["lot_id"].as_i64().unwrap();
    assert_eq!(result["intake"]["due_on"], "2026-11-27");
    let quantities = db::query!(
        "SELECT jsonb_object_agg(chamber_id,quantity::text) FROM lot_portions p WHERE lot_id={lot}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    assert_eq!(quantities[&destination.to_string()], "50");
    assert_eq!(quantities[&next.to_string()], "40");
    assert_eq!(quantities[&terminal.to_string()], "10");
    let initial = lot_intakes::initial_chamber().await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM chamber_setpoint_history WHERE chamber_id={initial}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM chamber_setpoint_history WHERE chamber_id={destination}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        result,
        app.post(format!("/api/lot-registrations/{id}/publication"))
            .token(&token)
            .json(input)
            .await
            .assert_ok()
            .json()
    );
    assert_eq!(db::query!("SELECT count(*) FROM lots").scalar::<i64>().await?, Some(1));
    assert_eq!(lot_intakes::sync_due().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_failed_last_branch_rolls_back_the_entire_publication_but_keeps_saved_information(
    app: Application,
) -> laravel::Result<()> {
    let (token, _, destination, next) = setup(&app).await?;
    let mut draft = document(destination);
    draft["movements"] = json!([
        {"input":"intake","quantity":"40","destination_id":next,"occurred_on":"2026-12-01"},
        {"input":"1:remainder","quantity":"61","destination_id":next,"occurred_on":"2026-12-02"}
    ]);
    let id = save(&app, &token, draft).await;
    app.post(format!("/api/lot-registrations/{id}/publication"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Invalid remainder"}))
        .await
        .assert_status(422);
    assert_eq!(db::query!("SELECT count(*) FROM lots").scalar::<i64>().await?, Some(0));
    assert_eq!(
        db::query!("SELECT count(*) FROM production_commands")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    app.get(format!("/api/lot-registrations/{id}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("status", "pending");
    Ok(())
}

#[laravel::test]
async fn confirmed_current_presence_does_not_evaluate_unknown_history_as_missing_sensor_data(
    app: Application,
) -> laravel::Result<()> {
    let (token, _, destination, next) = setup(&app).await?;
    let mut draft = document(destination);
    draft["gaps"] = json!([{"from":"2026-11-27","to":"2026-12-09"}]);
    draft["movements"] = json!([{"input":"intake","quantity":"100","destination_id":next,"occurred_on":"2026-12-09","position_confirmation":true}]);
    let id = save(&app, &token, draft).await;
    let result=app.post(format!("/api/lot-registrations/{id}/publication")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Current presence known, intervening route unknown"})).await.assert_ok().json();
    assert_eq!(result["movements"][0]["fact_basis"], "position_confirmation");
    let lot = result["lot_id"].as_i64().unwrap();
    assert_eq!(chamber_control::current(next).await?["state"]["reference_lot_id"], lot);
    let movement = result["movements"][0]["operation_id"].as_i64().unwrap();
    app.get(format!("/api/movements/{movement}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.fact_basis", "position_confirmation");
    let route = app
        .get(format!("/api/lots/{lot}/route"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    assert!(
        route["movements"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["fact_basis"] == "position_confirmation")
    );
    app.get(format!("/api/lots/{lot}/portions"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.fact_basis", "position_confirmation");
    let trace = app
        .get(format!("/api/lots/{lot}/trace"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    let evidence = serde_json::to_string(&trace)?;
    assert!(evidence.contains("position_confirmation"));
    assert!(evidence.contains("history_knowledge"));
    assert!(evidence.contains("register_history"));
    let past = deviation_context::build(destination, laravel::now().timestamp()).await?;
    assert!(past.streams.is_empty());
    assert!(!past.unassigned.is_empty());
    assert!(
        past.unassigned
            .iter()
            .all(|interval| interval["reason"] == "unknown_route")
    );
    let current = deviation_context::build(next, laravel::now().timestamp()).await?;
    assert!(
        current
            .unassigned
            .iter()
            .all(|interval| interval["reason"] == "no_plan")
    );
    app.patch(format!("/api/lots/{lot}/history-knowledge"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Route now verified","gaps":[]}))
        .await
        .assert_ok();
    let restored = deviation_context::build(destination, laravel::now().timestamp()).await?;
    assert!(
        restored
            .unassigned
            .iter()
            .all(|interval| interval["reason"] == "no_plan")
    );
    app.get(format!("/api/lots/{lot}/history-knowledge"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("revisions", 2);
    Ok(())
}

#[laravel::test]
async fn saved_receipts_remain_identical_after_publication_and_published_drafts_are_immutable(
    app: Application,
) -> laravel::Result<()> {
    let (token, _, destination, _) = setup(&app).await?;
    let input = json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Complete history","document":document(destination)});
    let saved = app
        .post("/api/lot-registrations")
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .json();
    let id = saved["registration_id"].as_i64().unwrap();
    app.post(format!("/api/lot-registrations/{id}/publication"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Publish confirmed location"}))
        .await
        .assert_ok();
    assert_eq!(
        saved,
        app.post("/api/lot-registrations")
            .token(&token)
            .json(input)
            .await
            .assert_ok()
            .json()
    );
    app.get(format!("/api/lot-registrations/{id}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("status", "published");
    app.patch(format!("/api/lot-registrations/{id}")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Cannot rewrite publication","document":document(destination)}))
        .await.assert_status(422);
    Ok(())
}

#[laravel::test]
async fn descendant_confirmation_is_bound_to_the_exact_preview_and_current_route(
    app: Application,
) -> laravel::Result<()> {
    let (token, _, destination, next) = setup(&app).await?;
    let mut draft = document(destination);
    draft["movements"] = json!([{"input":"intake","quantity":"40","destination_id":next,"occurred_on":"2026-12-01"}]);
    let id = save(&app, &token, draft).await;
    let published = app
        .post(format!("/api/lot-registrations/{id}/publication"))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Publish"}))
        .await
        .assert_ok()
        .json();
    let lot = published["lot_id"].as_i64().unwrap();
    let path = format!("/api/lots/{lot}/intake");
    let route = app
        .get(format!("/api/lots/{lot}/route"))
        .token(&token)
        .await
        .assert_ok()
        .json();
    let mut input = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route["route_revision"],"received_on":"2026-11-13","reason":"Correct entry date"});
    let preview = app
        .patch(&path)
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .json();
    assert_eq!(preview["review_required"], true);
    app.assert_database_count("lot_intake_revisions", 0).await;
    input["reviewed_changes"] = json!([]);
    app.patch(&path)
        .token(&token)
        .json(input.clone())
        .await
        .assert_status(409);
    input["reviewed_changes"] = preview["changes"].clone();
    let portion = published["movements"][0]["moved_portion_id"].as_i64().unwrap();
    app.post(format!("/api/lot-portions/{portion}/movements")).token(&token)
        .json(json!({"command_id":str::uuid(),"quantity":"10","destination_id":destination,"occurred_on":"2026-12-10","reason":"New fact after review"})).await.assert_ok();
    app.patch(&path).token(&token).json(input).await.assert_status(409);
    app.assert_database_count("lot_intake_revisions", 0).await;
    Ok(())
}
