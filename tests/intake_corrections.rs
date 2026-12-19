#[path = "support/rules.rs"]
mod rules;
#[path = "support/schedule.rs"]
mod schedule;
use app::actions::{api_tokens, lot_intakes, plans};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Setup {
    actor: i64,
    token: String,
    initial: i64,
    destination: i64,
    other: i64,
    terminal: i64,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-09T11:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','Intake corrections') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Intake corrections", false, true, true, 365).await?;
    let initial = lot_intakes::initial_chamber().await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-104'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let terminal = db::query!("SELECT id FROM chambers WHERE kind = 'terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok(Setup {
        actor,
        token,
        initial,
        destination,
        other,
        terminal,
    })
}

async fn receive(app: &Application, s: &Setup, on: &str) -> Value {
    let response = app
        .post("/api/lots")
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"code":format!("INTAKE-{on}"),"quantity":"10",
            "occurred_on":on,"destination_id":s.destination,"reason":"Register intake"
        }))
        .await;
    response.assert_ok();
    response.json()
}

async fn intake(app: &Application, s: &Setup, lot: i64) -> Value {
    let response = app.get(format!("/api/lots/{lot}/intake")).token(&s.token).await;
    response.assert_ok();
    response.json()["data"].clone()
}

async fn route(app: &Application, s: &Setup, lot: i64) -> Value {
    let response = app.get(format!("/api/lots/{lot}/route")).token(&s.token).await;
    response.assert_ok();
    response.json()
}

async fn correction(app: &Application, s: &Setup, lot: i64) -> Value {
    json!({"command_id":str::uuid(),"expected_revision":intake(app,s,lot).await["revision"],
        "expected_route_revision":route(app,s,lot).await["route_revision"],"reason":"Correct original intake record"})
}

async fn assert_constraints() -> laravel::Result<()> {
    db::query!("SET CONSTRAINTS ALL IMMEDIATE; SET CONSTRAINTS ALL DEFERRED")
        .unprepared()
        .await?;
    Ok(())
}

#[laravel::test]
async fn resizing_an_intake_replays_whole_and_partial_branches_only_after_review(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let received = receive(&app, &s, "2026-11-10").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let initial = received["portion_id"].as_i64().unwrap();
    let split=app.post(format!("/api/lot-portions/{initial}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":s.terminal,"quantity":"4","occurred_on":"2026-12-09","reason":"Finish part"
    })).await;
    split.assert_ok();
    let remainder = split.json()["remainder_portion_id"].as_i64().unwrap();
    app.post(format!("/api/lot-portions/{remainder}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":s.other,"quantity":"6","occurred_on":"2026-12-09","reason":"Move all remaining"
    })).await.assert_ok();
    let path = format!("/api/lots/{lot}/quantity");
    let before = route(&app, &s, lot).await;
    let mut body = correction(&app, &s, lot).await;
    body["initial_quantity"] = json!("3");
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    body["initial_quantity"] = json!("8");
    let preview = app.patch(&path).token(&s.token).json(body.clone()).await;
    preview
        .assert_ok()
        .assert_json_path("review_required", true)
        .assert_json_path("changes.movements.0.after.quantity", "8")
        .assert_json_path("changes.movements.1.after.quantity", "4")
        .assert_json_path("changes.movements.2.after.quantity", "4");
    body["reviewed_changes"] = json!({});
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    assert_eq!(route(&app, &s, lot).await, before);
    body["reviewed_changes"] = preview.json()["changes"].clone();
    let saved = app.patch(&path).token(&s.token).json(body.clone()).await;
    saved.assert_ok().assert_json_path("revision", 1);
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(saved.json());
    body["command_id"] = json!(str::uuid());
    app.patch(&path).token(&s.token).json(body).await.assert_status(409);
    app.get(format!("/api/lots/{lot}"))
        .token(&s.token)
        .await
        .assert_json_path("unfinished_quantity", "4");
    let after = route(&app, &s, lot).await;
    let mut adjusted = json!({"command_id":str::uuid(),"expected_revision":1,"expected_route_revision":after["route_revision"],
        "initial_quantity":"3","reason":"Recount partial", "descendants":[{"movement_id":split.json()["operation_id"],"expected_revision":1,
        "definition":{"status":"corrected","quantity":"2","occurred_on":"2026-12-09","destination_id":s.terminal}}]});
    let preview = app.patch(&path).token(&s.token).json(adjusted.clone()).await;
    preview
        .assert_ok()
        .assert_json_path("changes.movements.2.after.quantity", "1");
    adjusted["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(&path).token(&s.token).json(adjusted).await.assert_ok();
    app.get(format!("/api/lots/{lot}/revisions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.initial_quantity", "3")
        .assert_json_path("data.1.initial_quantity", "8")
        .assert_json_path("data.2.initial_quantity", "10")
        .assert_json_path("data.2.receipt", received);
    app.get(format!("/api/lots/{lot}"))
        .token(&s.token)
        .await
        .assert_json_path("unfinished_quantity", "1");
    assert_constraints().await
}

#[laravel::test]
async fn pending_quantity_correction_survives_later_intake_transfer(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let received = receive(&app, &s, "2026-12-08").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let path = format!("/api/lots/{lot}/quantity");
    let mut body = correction(&app, &s, lot).await;
    for invalid in ["0", "1.5", "-1", "10"] {
        body["initial_quantity"] = json!(invalid);
        app.patch(&path)
            .token(&s.token)
            .json(body.clone())
            .await
            .assert_status(422);
    }
    body["initial_quantity"] = json!("14");
    let preview = app.patch(&path).token(&s.token).json(body.clone()).await;
    preview.assert_ok().assert_json_count_at("changes.movements", 0);
    body["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
    let mut date = correction(&app, &s, lot).await;
    date["received_on"] = json!("2026-11-10");
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(date)
        .await
        .assert_ok();
    assert_eq!(route(&app, &s, lot).await["movements"][0]["quantity"], "14");
    app.get(format!("/api/lots/{lot}/revisions/2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("initial_quantity", "14");
    assert_constraints().await
}

#[laravel::test]
async fn pending_intake_correction_versions_date_and_destination_with_exact_retries(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-12-05").await;
    let lot = original["lot_id"].as_i64().unwrap();
    let original_command = original["operation_id"].as_i64().unwrap();
    let history = format!("/api/lots/{lot}/intake/revisions");
    let original_snapshot = app.get(format!("{history}/0")).token(&s.token).await.json();
    let before_route = route(&app, &s, lot).await;
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-12-03");
    body["destination_id"] = json!(s.other);
    let path = format!("/api/lots/{lot}/intake");
    let response = app.patch(&path).token(&s.token).json(body.clone()).await;
    response
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("data.received_on", "2026-12-03")
        .assert_json_path("data.due_on", "2026-12-18")
        .assert_json_path("data.destination_id", s.other)
        .assert_json_path("data.status", "pending");
    let first = response.json();
    assert_eq!(
        route(&app, &s, lot).await["route_revision"].as_i64(),
        before_route["route_revision"].as_i64().map(|n| n + 1)
    );
    let retry = app.patch(&path).token(&s.token).json(body.clone()).await;
    retry.assert_ok();
    assert_eq!(retry.json(), first);
    let mut reused = body;
    reused["destination_id"] = json!(s.destination);
    app.patch(&path).token(&s.token).json(reused).await.assert_status(409);
    assert_eq!(
        app.get(format!("{history}/0")).token(&s.token).await.json(),
        original_snapshot
    );
    app.get(format!("{history}?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.actor_id")
        .assert_json_path("next_before", 1);
    app.get(format!("{history}?limit=1&before=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 0)
        .assert_json_path("next_before", Value::Null);
    app.get(format!("/api/lots/{lot}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.created_on", "2026-12-03");
    app.assert_database_has(
        "lot_intakes",
        json!({"lot_id":lot,"received_on":"2026-12-05","destination_id":s.destination}),
    )
    .await;
    assert_eq!(
        db::query!("SELECT receipt FROM production_commands WHERE id = {original_command}")
            .scalar::<Value>()
            .await?,
        Some(original)
    );
    assert_eq!(
        db::query!("SELECT starts_on::text FROM effective_portions WHERE lot_id = {lot}")
            .scalar::<String>()
            .await?,
        Some("2026-12-03".into())
    );
    app.assert_database_count("lot_intake_revisions", 1).await;
    app.assert_database_count("lot_revisions", 1).await;
    assert_constraints().await
}

#[laravel::test]
async fn managed_transition_and_origin_cannot_be_edited_through_generic_apis(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-11-15").await;
    let lot = original["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let before = route(&app, &s, lot).await;
    let movement = before["movements"][0]["movement_id"].as_i64().unwrap();
    let base = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":before["route_revision"],"reason":"Forbidden independent edit"});
    for (field, value) in [
        ("quantity", json!("9")),
        ("occurred_on", json!("2026-12-01")),
        ("destination_id", json!(s.other)),
        ("status", json!("cancelled")),
    ] {
        let mut body = base.clone();
        body[field] = value;
        app.patch(format!("/api/movements/{movement}"))
            .token(&s.token)
            .json(body)
            .await
            .assert_status(422);
    }
    for status in ["corrected", "cancelled"] {
        let mut body = base.clone();
        body["status"] = json!(status);
        body["occurred_on"] = json!("2026-11-30");
        body["destination_id"] = if status == "corrected" {
            json!(s.other)
        } else {
            Value::Null
        };
        body["quantity"] = if status == "corrected" {
            json!("10")
        } else {
            Value::Null
        };
        app.patch(format!("/api/movements/{movement}"))
            .token(&s.token)
            .json(body)
            .await
            .assert_status(422);
    }
    let mut lot_body = base;
    lot_body["created_on"] = json!("2026-11-14");
    app.patch(format!("/api/lots/{lot}"))
        .token(&s.token)
        .json(lot_body.clone())
        .await
        .assert_status(422);
    lot_body["code"] = json!("EDITED");
    app.patch(format!("/api/lots/{lot}"))
        .token(&s.token)
        .json(lot_body)
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    app.assert_database_count("lot_revisions", 0).await;
    assert_constraints().await
}

#[laravel::test]
async fn historical_intake_correction_replays_descendants_without_rewriting_original_dates(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, "2026-12-08").await;
    let original = receive(&app, &s, "2026-11-10").await;
    let lot = original["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let before = route(&app, &s, lot).await;
    let portion = before["movements"][0]["outputs"][0]["id"].as_i64().unwrap();
    let child = app.post(format!("/api/lot-portions/{portion}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":s.terminal,"quantity":"4","occurred_on":"2026-12-09","reason":"Finish part"
    })).await;
    child.assert_ok();
    let child = child.json();
    let child_id = child["operation_id"].as_i64().unwrap();
    let evidence = db::query!(
        "SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM production_commands c WHERE c.id IN (
        SELECT command_id FROM lot_portions WHERE lot_id = {lot})"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-11-12");
    body["destination_id"] = json!(s.other);
    let preview = app
        .patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body.clone())
        .await;
    preview.assert_ok().assert_json_path("review_required", true);
    app.assert_database_count("lot_intake_revisions", 0).await;
    body["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("data.exit_on", "2026-11-27")
        .assert_json_path("data.destination_entered_on", "2026-11-27")
        .assert_json_path("data.status", "transferred");
    let updated = route(&app, &s, lot).await;
    assert_eq!(updated["movements"][0]["occurred_on"], "2026-11-27");
    assert_eq!(updated["movements"][0]["destination_id"], s.other);
    assert_eq!(updated["movements"][1]["occurred_on"], "2026-12-09");
    assert_eq!(updated["movements"][1]["revision"], 1);
    assert_eq!(
        db::query!("SELECT receipt FROM production_commands WHERE id = {child_id}")
            .scalar::<Value>()
            .await?,
        Some(child)
    );
    for row in evidence.as_array().unwrap() {
        let id = row["id"].as_i64().unwrap();
        assert_eq!(
            db::query!("SELECT to_jsonb(c) FROM production_commands c WHERE id = {id}")
                .scalar::<Value>()
                .await?,
            Some(row.clone())
        );
    }
    let leaves = db::query!(
        "SELECT jsonb_object_agg(chamber_id,quantity::text) FROM effective_portion_stays
        WHERE lot_id = {lot} AND ends_on IS NULL"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    assert_eq!(leaves[s.other.to_string()], "6");
    assert_eq!(leaves[s.terminal.to_string()], "4");
    assert_constraints().await
}

#[laravel::test]
async fn moving_a_completed_intake_back_to_pending_reuses_one_transition_when_due(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-11-15").await;
    let lot = original["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let movement = intake(&app, &s, lot).await["movement_id"].clone();
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-12-05");
    body["destination_id"] = json!(s.other);
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("data.status", "pending")
        .assert_json_path("data.due_on", "2026-12-20");
    let pending = route(&app, &s, lot).await;
    assert_eq!(pending["movements"][0]["status"], "cancelled");
    assert_eq!(pending["movements"][0]["outputs"][0]["chamber_id"], s.initial);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert_constraints().await?;
    app.travel_to("2026-12-20T00:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 1);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let transferred = route(&app, &s, lot).await;
    assert_eq!(transferred["movements"][0]["movement_id"], movement);
    assert_eq!(transferred["movements"][0]["revision"], 2);
    assert_eq!(transferred["movements"][0]["destination_id"], s.other);
    assert_eq!(transferred["movements"][0]["occurred_on"], "2026-12-20");
    app.assert_database_count("lot_intake_transfers", 1).await;
    assert_constraints().await
}

#[laravel::test]
async fn incompatible_descendants_rollback_the_entire_intake_correction(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-11-15").await;
    let lot = original["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let portion = route(&app, &s, lot).await["movements"][0]["outputs"][0]["id"].clone();
    app.post(format!("/api/lot-portions/{portion}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":s.terminal,"quantity":"4","occurred_on":"2026-12-09","reason":"Finish part"
    })).await.assert_ok();
    let before = route(&app, &s, lot).await;
    let before_intake = intake(&app, &s, lot).await;
    let commands = db::query!("SELECT count(*) FROM production_commands")
        .scalar::<i64>()
        .await?;
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-12-05");
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, lot).await, before);
    assert_eq!(intake(&app, &s, lot).await, before_intake);
    assert_eq!(
        db::query!("SELECT count(*) FROM production_commands")
            .scalar::<i64>()
            .await?,
        commands
    );
    app.assert_database_count("lot_intake_revisions", 0).await;
    app.assert_database_count("movement_revisions", 0).await;
    app.assert_database_count("lot_revisions", 0).await;
    assert_constraints().await
}

#[laravel::test]
async fn intake_corrections_enforce_access_validation_and_both_revision_tokens(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-12-05").await;
    let lot = original["lot_id"].as_i64().unwrap();
    let path = format!("/api/lots/{lot}/intake");
    let mut body = correction(&app, &s, lot).await;
    body["destination_id"] = json!(s.other);
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 365).await?;
    app.patch(&path).json(body.clone()).await.assert_status(401);
    app.patch(&path)
        .token(&read)
        .json(body.clone())
        .await
        .assert_status(403);
    app.get(format!("{path}/revisions")).await.assert_status(401);
    app.get(format!("{path}/revisions/0")).await.assert_status(401);
    app.get(format!("{path}/revisions")).token(&read).await.assert_ok();
    app.get(format!("{path}/revisions/99"))
        .token(&read)
        .await
        .assert_status(404);
    for (field, value) in [
        ("received_on", json!("2026-12-10")),
        ("received_on", json!("0000-01-01")),
        ("received_on", Value::Null),
        ("destination_id", json!(s.initial)),
        ("destination_id", json!(s.terminal)),
        ("reason", json!("")),
        ("quantity", json!("9")),
    ] {
        let mut bad = body.clone();
        bad[field] = value;
        app.patch(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    for field in ["expected_revision", "expected_route_revision"] {
        let mut stale = body.clone();
        stale[field] = json!(99);
        app.patch(&path).token(&s.token).json(stale).await.assert_status(409);
    }
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
    assert!(!lot_intakes::blocks_archive(s.destination).await?);
    assert!(lot_intakes::blocks_archive(s.other).await?);
    assert_constraints().await
}

#[laravel::test]
async fn historical_date_correction_keeps_an_archived_destination_without_reopening_occupancy(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-11-15").await;
    let lot = original["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let portion = route(&app, &s, lot).await["movements"][0]["outputs"][0]["id"].clone();
    app.post(format!("/api/lot-portions/{portion}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":s.terminal,"quantity":"10","occurred_on":"2026-12-09","reason":"Finish all"
    })).await.assert_ok();
    let (_, catalogue) = api_tokens::issue(s.actor, "Archive", true, true, true, 365).await?;
    app.post(format!("/api/chambers/{}/archive", s.destination))
        .token(&catalogue)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"reason":"Historical chamber is empty"
        }))
        .await
        .assert_ok();
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-11-16");
    let preview = app
        .patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body.clone())
        .await;
    preview.assert_ok().assert_json_path("review_required", true);
    body["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("data.destination_id", s.destination)
        .assert_json_path("data.due_on", "2026-12-01");
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM effective_portion_stays WHERE lot_id = {lot}
        AND chamber_id = {s.destination} AND ends_on IS NULL"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    let mut future = correction(&app, &s, lot).await;
    future["received_on"] = json!("2026-12-05");
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(future)
        .await
        .assert_status(422);
    assert_eq!(intake(&app, &s, lot).await["received_on"], "2026-11-16");
    assert_constraints().await
}

#[laravel::test]
async fn correcting_a_pending_intake_to_a_past_date_materializes_the_whole_derived_transfer(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, "2026-12-05").await;
    let lot = original["lot_id"].as_i64().unwrap();
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-11-15");
    body["destination_id"] = json!(s.other);
    let response = app
        .patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body.clone())
        .await;
    response
        .assert_ok()
        .assert_json_path("data.status", "transferred")
        .assert_json_path("data.due_on", "2026-11-30");
    let result = response.json();
    assert_eq!(
        app.patch(format!("/api/lots/{lot}/intake"))
            .token(&s.token)
            .json(body)
            .await
            .json(),
        result
    );
    let route = route(&app, &s, lot).await;
    assert_eq!(route["movement_count"], 1);
    assert_eq!(route["movements"][0]["destination_id"], s.other);
    assert_eq!(route["movements"][0]["quantity"], "10");
    assert_eq!(route["movements"][0]["occurred_on"], "2026-11-30");
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert_constraints().await
}

#[laravel::test]
async fn correcting_managed_origin_automatically_resolves_new_oldest_reference_ties(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let oldest = receive(&app, &s, "2026-12-01").await;
    let next = receive(&app, &s, "2026-12-02").await;
    receive(&app, &s, "2026-12-02").await;
    let lot = oldest["lot_id"].as_i64().unwrap();
    let mut body = correction(&app, &s, lot).await;
    body["received_on"] = json!("2026-12-03");
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok();
    app.get(format!("/api/chambers/{}/setpoint", s.initial))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("state.reference_lot_id", next["lot_id"].clone());
    assert_constraints().await
}

#[laravel::test]
async fn intake_replay_uses_final_origin_before_reference_selection_and_preserves_another_lots_manual(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let plan = plans::register(
        s.actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "intake-manual-reference".into(),
            name: "Stable stage".into(),
            reason: "Test".into(),
        },
    )
    .await?;
    let version = plans::publish(
        plan.id,
        s.actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 0,
            title: "Stable".into(),
            reason: "Test".into(),
            steps: serde_json::from_value(json!([{"name":"Stable","duration_days":null,
            "temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}]))?,
        },
    )
    .await?;
    schedule::set(s.destination, s.actor, Some(version)).await?;
    let governed = receive(&app, &s, "2026-11-20").await;
    let arriving = app
        .post("/api/lots")
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"code":"OLDER-BEFORE-CORRECTION","quantity":"10",
            "occurred_on":"2026-11-10","destination_id":s.other,"reason":"Register earlier lot elsewhere"
        }))
        .await;
    arriving.assert_ok();
    let arriving = arriving.json()["lot_id"].as_i64().unwrap();
    lot_intakes::sync_due().await?;
    let manual = app
        .post(format!("/api/chambers/{}/manual-setpoints", s.destination))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":app.get(format!("/api/chambers/{}/setpoint",s.destination)).token(&s.token).await.json()["revision"],"reason":"Manual control","limits":{"temperature_min":"17","temperature_max":"30","humidity_min":"50","humidity_max":"90"}
        }))
        .await;
    manual.assert_ok().assert_json_path("state.mode", "manual");
    let manual_id = manual.json()["state"]["active_manual_id"].as_i64().unwrap();
    let mut body = correction(&app, &s, arriving).await;
    body["received_on"] = json!("2026-11-22");
    body["destination_id"] = json!(s.destination);
    app.patch(format!("/api/lots/{arriving}/intake"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok();
    app.get(format!("/api/chambers/{}/setpoint", s.destination))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("state.reference_lot_id", governed["lot_id"].clone())
        .assert_json_path("state.active_manual_id", manual_id)
        .assert_json_path("state.mode", "manual");
    app.assert_database_missing("manual_setpoint_endings", json!({"manual_id":manual_id}))
        .await;
    assert_constraints().await
}
