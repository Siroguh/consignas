use app::actions::{api_tokens, chamber_control, chamber_plans, plans, production};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Setup {
    actor: i64,
    token: String,
    chamber: i64,
    other: i64,
    terminal: i64,
    version: i64,
    next: i64,
}

fn stages(final_min: &str) -> Vec<plans::Step> {
    let rules = json!([
        {"metric":"temperature", "mode":"continuous", "permitted_below":"0", "permitted_above":"1", "duration_hours":"2", "window_hours":null},
        {"metric":"humidity", "mode":"cumulative", "permitted_below":"2", "permitted_above":"2", "duration_hours":"2", "window_hours":"8"}
    ]);
    serde_json::from_value(json!([
        {"name":"First", "duration_days":10, "temperature_min":"4", "temperature_max":"8", "humidity_min":"60", "humidity_max":"80", "rules":rules},
        {"name":"Final", "duration_days":null, "temperature_min":final_min, "temperature_max":"25", "humidity_min":"65", "humidity_max":"85", "rules":rules}
    ])).unwrap()
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T11:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person','Production operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Production test", false, true, true, 365).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let terminal = db::query!("SELECT id FROM chambers WHERE kind = 'terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let plan = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "production-test".into(),
            name: "Production".into(),
            reason: "Test plan".into(),
        },
    )
    .await?;
    let version = plans::publish(
        plan.id,
        actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 0,
            title: "Original".into(),
            reason: "Original stages".into(),
            steps: stages("12"),
        },
    )
    .await?;
    let next = plans::publish(
        plan.id,
        actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 1,
            title: "Updated".into(),
            reason: "Updated stages".into(),
            steps: stages("22"),
        },
    )
    .await?;
    for id in [chamber, other] {
        chamber_plans::publish(
            id,
            actor,
            &chamber_plans::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Initial assignment".into(),
                intervals: vec![chamber_plans::Interval {
                    plan_version_id: version,
                    starts_on: "2026-01-01".parse()?,
                    ends_on: None,
                }],
            },
        )
        .await?;
    }
    Ok(Setup {
        actor,
        token,
        chamber,
        other,
        terminal,
        version,
        next,
    })
}

fn reception(destination: i64, on: &str, quantity: &str) -> Value {
    json!({"command_id":str::uuid(), "code":format!("LOT-{on}"), "quantity":quantity,
        "unit":"pieces", "destination_id":destination, "occurred_on":on, "reason":"Receive lot"})
}

fn legacy_reception(chamber: i64, origin: &str, quantity: &str) -> production::Reception {
    production::Reception {
        command_id: str::uuid(),
        code: format!("LOT-{origin}"),
        created_on: origin.parse().unwrap(),
        quantity: quantity.into(),
        unit: "pieces".into(),
        chamber_id: chamber,
        occurred_on: "2026-12-08".parse().unwrap(),
        reason: "Legacy lot fixture".into(),
    }
}

async fn receive(_app: &Application, s: &Setup, chamber: i64, origin: &str, quantity: &str) -> Value {
    production::receive(s.actor, &legacy_reception(chamber, origin, quantity))
        .await
        .expect("Receive legacy lot fixture")
}

async fn current(app: &Application, s: &Setup, chamber: i64) -> Value {
    let response = app
        .get(format!("/api/chambers/{chamber}/setpoint"))
        .token(&s.token)
        .await;
    response.assert_ok();
    response.json()
}

fn manual(revision: i64, min: &str) -> Value {
    json!({"command_id":str::uuid(), "expected_revision":revision, "reason":"Operator adjustment",
        "limits":{"temperature_min":min, "temperature_max":"30", "humidity_min":"50", "humidity_max":"90"}})
}

async fn apply(app: &Application, s: &Setup) -> Value {
    let revision = current(app, s, s.chamber).await["revision"].as_i64().unwrap();
    let response = app
        .post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(manual(revision, "17"))
        .await;
    response
        .assert_ok()
        .assert_json_path("state.mode", "manual")
        .assert_json_path("state.applied.temperature_min", "17");
    response.json()
}

fn movement(destination: i64, quantity: &str) -> Value {
    json!({"command_id":str::uuid(), "destination_id":destination, "quantity":quantity,
        "occurred_on":"2026-12-08", "reason":"Move portion"})
}

async fn move_to(app: &Application, s: &Setup, portion: &Value, destination: i64, quantity: &str) -> Value {
    let response = app
        .post(format!("/api/lot-portions/{}/movements", portion.as_i64().unwrap()))
        .token(&s.token)
        .json(movement(destination, quantity))
        .await;
    response.assert_ok();
    response.json()
}

#[laravel::test]
async fn applying_a_new_plan_ends_manual_and_applies_actual_new_limits_in_the_same_transaction(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let manual = apply(&app, &s).await;
    assert_eq!(manual["state"]["nominal"]["temperature_min"], "12");
    let response = app
        .post(format!("/api/chambers/{}/plan-revisions", s.chamber))
        .token(&s.token)
        .json(json!({
        "command_id":str::uuid(), "expected_revision":1, "reason":"New plan today", "intervals":[
            {"plan_version_id":s.version, "starts_on":"2026-01-01", "ends_on":"2026-12-08"},
            {"plan_version_id":s.next, "starts_on":"2026-12-08", "ends_on":null}
        ]}))
        .await;
    response.assert_ok();
    let state = db::query!("SELECT snapshot FROM chamber_controls WHERE chamber_id = {s.chamber}")
        .scalar::<Value>()
        .await?
        .unwrap();
    assert_eq!(state["mode"], "automatic");
    assert_eq!(state["applied"]["temperature_min"], "22");
    assert_eq!(state["reference_lot_id"], lot["lot_id"]);
    assert!(state["active_manual_id"].is_null());
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.actor_id", s.actor)
        .assert_json_path("data.0.nominal.temperature_min", "12")
        .assert_json_path("data.0.limits.temperature_min", "17")
        .assert_json_path("data.0.ending.cause", "plan_changed")
        .assert_json_path("data.0.ending.effective_on", "2026-12-08");
    app.assert_database_count("manual_setpoint_endings", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn scheduled_plan_changes_end_manual_at_madrid_midnight_without_another_write(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    apply(&app, &s).await;
    app.post(format!("/api/chambers/{}/plan-revisions", s.chamber))
        .token(&s.token)
        .json(json!({
        "command_id":str::uuid(), "expected_revision":1, "reason":"Schedule plan", "intervals":[
            {"plan_version_id":s.version, "starts_on":"2026-01-01", "ends_on":"2026-12-10"},
            {"plan_version_id":s.next, "starts_on":"2026-12-10", "ends_on":null}]}))
        .await
        .assert_ok();
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
    app.travel_to("2026-12-09T22:59:59Z".parse::<Timestamp>()?);
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
    app.travel_to("2026-12-09T23:00:00Z".parse::<Timestamp>()?);
    chamber_control::refresh_all().await?;
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["mode"], "automatic");
    assert_eq!(state["state"]["applied"]["temperature_min"], "22");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.effective_on", "2026-12-10");
    Ok(())
}

#[laravel::test]
async fn reference_departure_ends_manual_and_uses_the_oldest_remaining_lot(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let governing = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let oldest_remaining = receive(&app, &s, s.chamber, "2026-12-02", "5").await;
    receive(&app, &s, s.chamber, "2026-12-06", "4").await;
    apply(&app, &s).await;
    let moved = move_to(&app, &s, &governing["portion_id"], s.terminal, "10").await;
    assert_eq!(moved["source"]["state"]["reference_lot_id"], oldest_remaining["lot_id"]);
    assert_eq!(moved["source"]["state"]["mode"], "automatic");
    assert_eq!(moved["source"]["state"]["applied"]["temperature_min"], "4");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "reference_departed");
    app.get(format!("/api/lots/{}", governing["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", true);
    Ok(())
}

#[laravel::test]
async fn partial_reference_departure_and_other_lot_departure_do_not_end_manual(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let governing = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let other = receive(&app, &s, s.chamber, "2026-12-02", "5").await;
    let applied = apply(&app, &s).await;
    let partial = move_to(&app, &s, &governing["portion_id"], s.other, "4").await;
    assert_eq!(
        partial["source"]["state"]["active_manual_id"],
        applied["state"]["active_manual_id"]
    );
    assert_eq!(partial["destination"]["state"]["mode"], "automatic");
    move_to(&app, &s, &other["portion_id"], s.terminal, "5").await;
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
    app.assert_database_count("manual_setpoint_endings", 0).await;
    let emptied = move_to(&app, &s, &partial["remainder_portion_id"], s.terminal, "6").await;
    assert_eq!(emptied["source"]["state"]["mode"], "empty");
    assert!(emptied["source"]["state"]["applied"].is_null());
    assert!(emptied["source"]["state"]["reference_lot_id"].is_null());
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "empty");
    Ok(())
}

#[laravel::test]
async fn next_stage_ends_manual_but_final_stage_keeps_it_until_explicit_replacement_or_withdrawal(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    apply(&app, &s).await;
    app.travel_to("2026-12-10T23:00:00Z".parse::<Timestamp>()?);
    let automatic = current(&app, &s, s.chamber).await;
    assert_eq!(automatic["state"]["mode"], "automatic");
    assert_eq!(automatic["state"]["applied"]["temperature_min"], "12");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "stage_changed")
        .assert_json_path("data.0.ending.effective_on", "2026-12-11");
    let final_manual = apply(&app, &s).await;
    app.travel(15.days());
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["active_manual_id"],
        final_manual["state"]["active_manual_id"]
    );
    let replaced = apply(&app, &s).await;
    assert_ne!(
        replaced["state"]["active_manual_id"],
        final_manual["state"]["active_manual_id"]
    );
    let body = json!({"command_id":str::uuid(), "expected_revision":replaced["revision"],
        "manual_id":replaced["state"]["active_manual_id"], "reason":"Return to programmed limits"});
    let response = app
        .post(format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber))
        .token(&s.token)
        .json(body.clone())
        .await;
    response
        .assert_ok()
        .assert_json_path("state.mode", "automatic")
        .assert_json_path("state.applied.temperature_min", "12");
    app.post(format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "withdrawn")
        .assert_json_path("data.1.ending.cause", "replaced");
    Ok(())
}

#[laravel::test]
async fn skipped_plan_changes_cannot_resurrect_a_manual_even_when_the_original_plan_returns(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    apply(&app, &s).await;
    app.post(format!("/api/chambers/{}/plan-revisions", s.chamber))
        .token(&s.token)
        .json(json!({
        "command_id":str::uuid(), "expected_revision":1, "reason":"Temporary plan", "intervals":[
            {"plan_version_id":s.version, "starts_on":"2026-01-01", "ends_on":"2026-12-10"},
            {"plan_version_id":s.next, "starts_on":"2026-12-10", "ends_on":"2026-12-12"},
            {"plan_version_id":s.version, "starts_on":"2026-12-12", "ends_on":null}]}))
        .await
        .assert_ok();
    app.travel(7.days());
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["mode"], "automatic");
    assert_eq!(state["state"]["applied"]["temperature_min"], "12");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.effective_on", "2026-12-10")
        .assert_json_path("data.0.ending.cause", "plan_changed");
    Ok(())
}

#[laravel::test]
async fn http_receptions_require_chamber_102_and_matching_origin_and_replay_the_original_receipt(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let input = reception(s.other, "2026-12-08", "10");
    for (field, value) in [("chamber_id", json!(s.other)), ("created_on", json!("2026-11-20"))] {
        let mut invalid = input.clone();
        invalid[field] = value;
        app.post("/api/lots")
            .token(&s.token)
            .json(invalid)
            .await
            .assert_status(422);
    }
    app.assert_database_count("lots", 0).await;
    let received = app.post("/api/lots").token(&s.token).json(input.clone()).await;
    received.assert_ok();
    app.post("/api/lots")
        .token(&s.token)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(received.json());
    let mut conflicting = input;
    conflicting["quantity"] = json!("11");
    app.post("/api/lots")
        .token(&s.token)
        .json(conflicting)
        .await
        .assert_status(409);
    app.get(format!("/api/lots/{}", received.json()["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.created_on", "2026-12-08");
    app.get(format!("/api/lots/{}/portions", received.json()["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.chamber_id", s.chamber);
    app.assert_database_count("lots", 1).await;
    app.assert_database_count("production_commands", 1).await;
    Ok(())
}

#[laravel::test]
async fn portion_splits_preserve_exact_quantities_and_retries_cannot_move_product_twice(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "100").await;
    let path = format!("/api/lot-portions/{}/movements", lot["portion_id"]);
    let body = movement(s.other, "30");
    let moved = app.post(&path).token(&s.token).json(body.clone()).await;
    moved.assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(moved.json());
    app.post(&path)
        .token(&s.token)
        .json(movement(s.other, "1"))
        .await
        .assert_status(409);
    let lot_id = lot["lot_id"].as_i64().unwrap();
    let total = db::query!(
        "SELECT sum(p.quantity)::text FROM lot_portions p WHERE p.lot_id = {lot_id}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id)"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert_eq!(total, "100");
    app.get(format!("/api/lots/{}/portions", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get(format!("/api/lots/{}/portions?include_consumed=true", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 3);
    app.assert_database_count("production_commands", 2).await;
    app.assert_database_count("portion_consumptions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn production_accepts_only_whole_pieces_in_receptions_movements_and_corrections(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    for quantity in ["0", "-1", "1.5"] {
        app.post("/api/lots")
            .token(&s.token)
            .json(reception(s.other, "2026-12-08", quantity))
            .await
            .assert_invalid(&["quantity"]);
    }
    let mut kilos = reception(s.other, "2026-12-08", "10");
    kilos["unit"] = json!("kg");
    app.post("/api/lots")
        .token(&s.token)
        .json(kilos)
        .await
        .assert_invalid(&["unit"]);
    app.assert_database_count("lots", 0).await;

    let mut input = reception(s.other, "2026-12-08", "10");
    input.as_object_mut().unwrap().remove("unit");
    let received = app.post("/api/lots").token(&s.token).json(input).await;
    received.assert_ok().assert_json_path("unit", "pieces");
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    app.post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(movement(s.other, "2.5"))
        .await
        .assert_invalid(&["quantity"]);
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    app.post(format!("/api/movements/{}/revisions", moved["operation_id"]))
        .token(&s.token)
        .json(correction(0, Some(s.other), Some("3.5")))
        .await
        .assert_invalid(&["quantity"]);
    app.assert_database_count("production_commands", 3).await;
    app.assert_database_count("movement_revisions", 0).await;
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "10");
    Ok(())
}

#[laravel::test]
async fn a_lot_can_split_and_reunite_on_the_same_day_without_merging_lots_or_losing_its_route(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let neighbour = receive(&app, &s, s.chamber, "2026-12-01", "7").await;
    let split = move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    let reunited = move_to(&app, &s, &split["moved_portion_id"], s.chamber, "4").await;
    assert_eq!(reunited["lot_id"], lot["lot_id"]);
    let portions = app
        .get(format!("/api/lots/{}/portions", lot["lot_id"]))
        .token(&s.token)
        .await;
    portions.assert_ok().assert_json_count_at("data", 2);
    let portions = portions.json();
    let pieces = portions["data"].as_array().unwrap();
    assert!(
        pieces
            .iter()
            .all(|p| p["lot_id"] == lot["lot_id"] && p["chamber_id"] == s.chamber)
    );
    assert!(
        pieces
            .iter()
            .any(|p| p["quantity"] == "6" && p["parent_id"] == lot["portion_id"])
    );
    assert!(
        pieces
            .iter()
            .any(|p| p["quantity"] == "4" && p["parent_id"] == split["moved_portion_id"])
    );
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "10");
    app.get(format!("/api/lots/{}", neighbour["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "7");
    app.get(format!("/api/lots/{}/portions", neighbour["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", neighbour["portion_id"].clone());
    let trace = app
        .get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .token(&s.token)
        .await;
    trace.assert_ok().assert_json_path("movement_time_precision", "day");
    let trace = trace.json();
    let moves: Vec<_> = trace["operations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|op| op["kind"] == "move")
        .collect();
    assert_eq!(moves.len(), 2);
    assert_eq!(moves[0]["receipt"], reunited);
    assert_eq!(moves[1]["receipt"], split);
    assert!(moves.iter().all(|op| op["occurred_on"] == "2026-12-08"));
    assert_eq!(current(&app, &s, s.other).await["state"]["mode"], "empty");
    app.assert_database_count("lots", 2).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn future_receptions_and_movements_do_not_change_stock(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let input = reception(s.other, "2026-12-09", "10");
    app.post("/api/lots")
        .token(&s.token)
        .json(input)
        .await
        .assert_status(422);
    app.assert_database_count("lots", 0).await;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let mut input = movement(s.other, "4");
    input["occurred_on"] = json!("2026-12-09");
    app.post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(input)
        .await
        .assert_status(422);
    app.get(format!("/api/lots/{}/portions", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.chamber_id", s.chamber)
        .assert_json_path("data.0.quantity", "10");
    app.assert_database_count("production_commands", 1).await;
    Ok(())
}

#[laravel::test]
async fn failed_movements_roll_back_manual_termination_and_reference_changes(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let source = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    receive(&app, &s, s.other, "2026-12-01", "5").await;
    let applied = apply(&app, &s).await;
    let failed: laravel::Result<()> = db::transaction(async |_| {
        app::actions::production::move_portion(
            source["portion_id"].as_i64().unwrap(),
            s.actor,
            &app::actions::production::Movement {
                command_id: str::uuid(),
                quantity: "10".into(),
                destination_id: s.other,
                occurred_on: "2026-12-08".parse()?,
                next_reference_lot_id: None,
                reason: "Move then roll back".into(),
            },
        )
        .await?;
        Err(laravel::abort(409))
    })
    .await;
    assert!(failed.is_err());
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["active_manual_id"],
        applied["state"]["active_manual_id"]
    );
    app.assert_database_count("manual_setpoint_endings", 0).await;
    app.assert_database_count("portion_consumptions", 0).await;
    app.assert_database_count("lot_portions", 2).await;
    Ok(())
}

#[laravel::test]
async fn equal_oldest_dates_require_an_explicit_reference_choice(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let governing = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let manual = apply(&app, &s).await;
    receive(&app, &s, s.chamber, "2026-11-20", "4").await;
    let chosen = receive(&app, &s, s.chamber, "2026-11-20", "5").await;
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["reference_lot_id"], governing["lot_id"]);
    assert_eq!(state["state"]["active_manual_id"], manual["state"]["active_manual_id"]);
    let path = format!("/api/lot-portions/{}/movements", governing["portion_id"]);
    app.post(&path)
        .token(&s.token)
        .json(movement(s.terminal, "10"))
        .await
        .assert_invalid(&["next_reference_lot_id"]);
    let mut body = movement(s.terminal, "10");
    body["next_reference_lot_id"] = chosen["lot_id"].clone();
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("source.state.reference_lot_id", chosen["lot_id"].clone())
        .assert_json_path("source.state.mode", "automatic");
    Ok(())
}

#[laravel::test]
async fn manual_changes_enforce_permissions_revision_identity_and_valid_limits(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let (_, read) = api_tokens::issue(s.actor, "Plans only", false, true, false, 30).await?;
    app.post("/api/lots")
        .token(&read)
        .json(reception(s.other, "2026-12-08", "10"))
        .await
        .assert_status(403);
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let revision = current(&app, &s, s.chamber).await["revision"].as_i64().unwrap();
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    app.post(&path)
        .token(&read)
        .json(manual(revision, "17"))
        .await
        .assert_status(403);
    app.post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&read)
        .json(movement(s.terminal, "10"))
        .await
        .assert_status(403);
    let body = manual(revision, "17");
    let applied = app.post(&path).token(&s.token).json(body.clone()).await;
    applied.assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(applied.json());
    app.post(&path)
        .token(&s.token)
        .json(manual(revision, "18"))
        .await
        .assert_status(409);
    let mut changed = body;
    changed["limits"]["temperature_min"] = json!("18");
    app.post(&path).token(&s.token).json(changed).await.assert_status(409);
    let mut invalid = manual(applied.json()["revision"].as_i64().unwrap(), "17");
    invalid["limits"]["humidity_max"] = json!("101");
    app.post(&path)
        .token(&s.token)
        .json(invalid)
        .await
        .assert_invalid(&["limits.humidity_max"]);
    let mut spoofed = manual(revision, "17");
    spoofed["actor_id"] = json!(s.actor + 1);
    app.post(&path).token(&s.token).json(spoofed).await.assert_status(422);
    for path in [
        format!("/api/chambers/{}/setpoint", s.chamber),
        path,
        format!("/api/chambers/{}/setpoint-history", s.chamber),
        "/api/lots".into(),
    ] {
        app.get(path)
            .header("Accept", "application/json")
            .await
            .assert_status(401);
    }
    app.assert_database_count("manual_setpoints", 1).await;
    Ok(())
}

#[laravel::test]
async fn younger_arrivals_do_not_replace_the_reference_or_its_manual_setpoint(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let original = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let applied = apply(&app, &s).await;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["reference_lot_id"], original["lot_id"]);
    assert_eq!(state["state"]["active_manual_id"], applied["state"]["active_manual_id"]);
    assert_eq!(state["state"]["applied"]["temperature_min"], "17");
    app.assert_database_count("manual_setpoint_endings", 0).await;
    Ok(())
}

#[laravel::test]
async fn empty_or_unassigned_chambers_cannot_accept_unanchored_manual_setpoints(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let state = current(&app, &s, s.chamber).await;
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(manual(state["revision"].as_i64().unwrap(), "17"))
        .await
        .assert_status(409);
    let unassigned = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-104'")
        .scalar::<i64>()
        .await?
        .unwrap();
    receive(&app, &s, unassigned, "2026-11-20", "10").await;
    let state = current(&app, &s, unassigned).await;
    assert_eq!(state["state"]["mode"], "unassigned");
    app.post(format!("/api/chambers/{unassigned}/manual-setpoints"))
        .token(&s.token)
        .json(manual(state["revision"].as_i64().unwrap(), "17"))
        .await
        .assert_status(409);
    app.assert_database_count("manual_setpoints", 0).await;
    let backdated = reception(s.other, "2026-12-01", "10");
    app.post("/api/lots").token(&s.token).json(backdated).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn expired_overrides_are_not_revived_by_old_retries_or_repeated_refreshes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let state = current(&app, &s, s.chamber).await;
    let body = manual(state["revision"].as_i64().unwrap(), "17");
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let original = app.post(&path).token(&s.token).json(body.clone()).await;
    original.assert_ok();
    move_to(&app, &s, &lot["portion_id"], s.terminal, "10").await;
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(original.json());
    chamber_control::refresh_all().await?;
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "empty");
    let count = db::query!("SELECT count(*) FROM chamber_setpoint_history")
        .scalar::<i64>()
        .await?
        .unwrap();
    current(&app, &s, s.chamber).await;
    assert_eq!(
        db::query!("SELECT count(*) FROM chamber_setpoint_history")
            .scalar::<i64>()
            .await?
            .unwrap(),
        count
    );
    app.assert_database_count("manual_setpoint_endings", 1).await;
    Ok(())
}

#[laravel::test]
async fn production_and_manual_audit_evidence_cannot_be_rewritten(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    apply(&app, &s).await;
    move_to(&app, &s, &lot["portion_id"], s.terminal, "10").await;
    let edit: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE manual_setpoints SET limits = '{{}}'::jsonb")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(edit.is_err());
    let edit: laravel::Result<()> = db::transaction(async |_| {
        db::query!("DELETE FROM manual_setpoint_endings").delete().await?;
        Ok(())
    })
    .await;
    assert!(edit.is_err());
    let edit: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE lot_portions SET quantity = 999").update().await?;
        Ok(())
    })
    .await;
    assert!(edit.is_err());
    let edit: laravel::Result<()> = db::transaction(async |_| {
        db::query!("DELETE FROM chamber_setpoint_history").delete().await?;
        Ok(())
    })
    .await;
    assert!(edit.is_err());
    let extend: laravel::Result<()> = db::transaction(async |_| {
        db::query!(
            "INSERT INTO lot_portions(lot_id, chamber_id, quantity, parent_id, command_id)
            SELECT lot_id, chamber_id, 1, id, command_id FROM lot_portions LIMIT 1"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await;
    assert!(extend.is_err());
    Ok(())
}

#[laravel::test]
async fn an_older_arrival_becomes_reference_and_applies_its_consignment_stage(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    apply(&app, &s).await;
    let older = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    assert_eq!(older["setpoint"]["state"]["reference_lot_id"], older["lot_id"]);
    assert_eq!(older["setpoint"]["state"]["mode"], "automatic");
    assert_eq!(older["setpoint"]["state"]["applied"]["temperature_min"], "12");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "reference_replaced");
    let younger = receive(&app, &s, s.chamber, "2026-12-08", "3").await;
    assert_eq!(younger["setpoint"]["state"]["reference_lot_id"], older["lot_id"]);
    Ok(())
}

#[laravel::test]
async fn an_older_transferred_portion_takes_over_an_occupied_destination(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let older = receive(&app, &s, s.other, "2026-11-20", "10").await;
    apply(&app, &s).await;
    let moved = move_to(&app, &s, &older["portion_id"], s.chamber, "4").await;
    assert_eq!(moved["destination"]["state"]["reference_lot_id"], older["lot_id"]);
    assert_eq!(moved["destination"]["state"]["applied"]["temperature_min"], "12");
    assert_eq!(moved["destination"]["state"]["mode"], "automatic");
    assert_eq!(moved["source"]["state"]["reference_lot_id"], older["lot_id"]);
    Ok(())
}

async fn movement_patch(app: &Application, s: &Setup, moved: &Value) -> Value {
    let response = app
        .get(format!("/api/movements/{}", moved["operation_id"]))
        .token(&s.token)
        .await;
    response.assert_ok();
    let current = response.json();
    json!({"command_id":str::uuid(),"expected_revision":current["data"]["revision"],
        "expected_route_revision":current["route_revision"],"reason":"Correct recorded movement"})
}

#[laravel::test]
async fn partial_movement_edits_keep_omitted_values_and_replay_before_resolving_current_state(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let path = format!("/api/movements/{}", moved["operation_id"]);
    app.get(format!("{path}/revisions?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 0)
        .assert_json_path("data.0.receipt", moved.clone())
        .assert_json_path("next_before", Value::Null);
    let mut input = movement_patch(&app, &s, &moved).await;
    input["quantity"] = json!("4");
    let first = app.patch(&path).token(&s.token).json(input.clone()).await;
    first.assert_ok().assert_json_path("revision", 1);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.quantity", "4")
        .assert_json_path("data.destination_id", s.other)
        .assert_json_path("data.occurred_on", "2026-12-08")
        .assert_json_path("data.lot_created_on", "2026-11-20")
        .assert_json_path("data.input_portion_id", lot["portion_id"].clone());
    let mut next = movement_patch(&app, &s, &moved).await;
    next["destination_id"] = json!(s.terminal);
    app.patch(&path).token(&s.token).json(next).await.assert_ok();
    app.patch(&path)
        .token(&s.token)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(first.json());
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.quantity", "4")
        .assert_json_path("data.destination_id", s.terminal)
        .assert_json_path("data.revision", 2);
    input["destination_id"] = Value::Null;
    app.patch(&path).token(&s.token).json(input).await.assert_status(409);
    app.get(format!("{path}/revisions?limit=1&before=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.quantity", "6")
        .assert_json_path("data.0.actor_id", s.actor)
        .assert_json_path("data.0.receipt", moved);
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "6");
    app.assert_database_count("movement_revisions", 2).await;
    Ok(())
}

#[laravel::test]
async fn partial_cancellation_normalizes_fields_restores_stock_and_requires_explicit_reactivation(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.terminal, "10").await;
    apply(&app, &s).await;
    let path = format!("/api/movements/{}", moved["operation_id"]);
    let mut input = movement_patch(&app, &s, &moved).await;
    input["status"] = json!("cancelled");
    input["destination_id"] = json!(s.terminal);
    input["quantity"] = json!("10");
    let cancelled = app.patch(&path).token(&s.token).json(input.clone()).await;
    cancelled.assert_ok().assert_json_path("status", "cancelled");
    let effective = app.get(&path).token(&s.token).await;
    effective
        .assert_ok()
        .assert_json_path("data.destination_id", Value::Null)
        .assert_json_path("data.quantity", Value::Null)
        .assert_json_path("data.occurred_on", "2026-12-08")
        .assert_json_count_at("data.outputs", 1)
        .assert_json_path("data.outputs.0.branch", "restored")
        .assert_json_path("data.outputs.0.quantity", "10")
        .assert_json_path("data.outputs.0.chamber_id", s.chamber);
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["reference_lot_id"],
        lot["lot_id"]
    );
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "automatic");
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", false)
        .assert_json_path("unfinished_quantity", "10");
    let mut reactivate = movement_patch(&app, &s, &moved).await;
    reactivate["status"] = json!("corrected");
    app.patch(&path)
        .token(&s.token)
        .json(reactivate.clone())
        .await
        .assert_status(422);
    reactivate["destination_id"] = json!(s.other);
    reactivate["quantity"] = json!("3");
    app.patch(&path).token(&s.token).json(reactivate).await.assert_ok();
    app.patch(&path)
        .token(&s.token)
        .json(input)
        .await
        .assert_ok()
        .assert_exact_json(cancelled.json());
    app.assert_database_count("movement_revisions", 2).await;
    app.get(format!("{path}/revisions?limit=1&before=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.destination_id", s.terminal)
        .assert_json_path("data.0.receipt", moved);
    Ok(())
}

#[laravel::test]
async fn partial_movement_edits_validate_permissions_fields_and_both_revision_tokens(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let path = format!("/api/movements/{}", moved["operation_id"]);
    let mut input = movement_patch(&app, &s, &moved).await;
    input["quantity"] = json!("4");
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 365).await?;
    app.get(&path).await.assert_status(401);
    app.get(&path).token(&read).await.assert_ok();
    app.get("/api/movements/9223372036854775807")
        .token(&read)
        .await
        .assert_status(404);
    app.patch(&path).json(input.clone()).await.assert_status(401);
    app.patch(&path)
        .token(&read)
        .json(input.clone())
        .await
        .assert_status(403);
    for (field, value) in [
        ("quantity", Value::Null),
        ("quantity", json!("2.5")),
        ("destination_id", Value::Null),
        ("occurred_on", Value::Null),
        ("occurred_on", json!("2026-12-09")),
        ("actor_id", json!(s.actor)),
        ("status", json!("finished")),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        app.patch(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    let mut empty = input.clone();
    empty.as_object_mut().unwrap().remove("quantity");
    app.patch(&path).token(&s.token).json(empty).await.assert_status(422);
    let mut stale = input.clone();
    stale["expected_revision"] = json!(1);
    app.patch(&path).token(&s.token).json(stale).await.assert_status(409);
    let mut missing = input.clone();
    missing.as_object_mut().unwrap().remove("expected_route_revision");
    app.patch(&path).token(&s.token).json(missing).await.assert_status(422);
    move_to(&app, &s, &moved["remainder_portion_id"], s.terminal, "4").await;
    app.patch(&path).token(&s.token).json(input).await.assert_status(409);
    app.assert_database_count("movement_revisions", 0).await;
    Ok(())
}

#[laravel::test]
async fn partial_ancestor_edits_replay_descendants_atomically_and_preserve_provenance(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let child = move_to(&app, &s, &moved["moved_portion_id"], s.terminal, "4").await;
    let path = format!("/api/movements/{}", moved["operation_id"]);
    let before = route(&app, &s, &lot).await;
    let mut input = movement_patch(&app, &s, &moved).await;
    input["quantity"] = json!("3");
    app.patch(&path)
        .token(&s.token)
        .json(input.clone())
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, &lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    input["descendants"] = json!([descendant(&child, Some(s.terminal), Some("2"), Value::Null)]);
    let preview = app.patch(&path).token(&s.token).json(input.clone()).await;
    preview.assert_ok().assert_json_path("review_required", true);
    assert_eq!(route(&app, &s, &lot).await, before);
    input["reviewed_changes"] = preview.json()["changes"].clone();
    let edited = app.patch(&path).token(&s.token).json(input).await;
    edited.assert_ok().assert_json_count_at("replayed_movements", 2);
    let receipt = edited.json();
    app.get(format!("/api/movements/{}", child["operation_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.quantity", "2")
        .assert_json_path("data.revision", 1)
        .assert_json_path("data.input_portion_id", receipt["branches"]["moved"].clone());
    let lot_id = lot["lot_id"].as_i64().unwrap();
    assert_eq!(
        db::query!(
            "SELECT sum(quantity)::text FROM effective_portion_stays WHERE lot_id = {lot_id} AND ends_on IS NULL"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("10")
    );
    app.get(format!("/api/lots/{lot_id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "8")
        .assert_json_path("data.created_on", "2026-11-20");
    app.get(format!("/api/movements/{}/revisions?before=1", child["operation_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.receipt", child);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

fn correction(revision: i32, destination: Option<i64>, quantity: Option<&str>) -> Value {
    json!({"command_id":str::uuid(),"expected_revision":revision,"reason":"Correct the recorded movement",
        "status":if destination.is_some(){"corrected"}else{"cancelled"},"destination_id":destination,
        "quantity":quantity,"occurred_on":"2026-12-08"})
}

#[laravel::test]
async fn saving_only_manual_limits_creates_one_incident_with_all_affected_lots_atomically(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let young = receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let key = str::uuid().to_string();
    let body =
        json!({"limits":{"temperature_min":"17","temperature_max":"30","humidity_min":"50","humidity_max":"90"}});
    let saved = app
        .post(&path)
        .token(&s.token)
        .header("Idempotency-Key", &key)
        .json(body.clone())
        .await;
    saved.assert_ok();
    app.post(&path)
        .token(&s.token)
        .header("Idempotency-Key", &key)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(saved.json());
    let all = app.get("/api/incidents").token(&s.token).await;
    all.assert_ok();
    let all = all.json();
    let manuals: Vec<_> = all["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["category"] == "manual_setpoint")
        .collect();
    assert_eq!(manuals.len(), 1);
    let incident = manuals[0];
    assert_eq!(incident["fact_status"], "active");
    assert_eq!(incident["lots"].as_array().unwrap().len(), 2);
    let detail = app
        .get(format!("/api/incidents/{}", incident["id"]))
        .token(&s.token)
        .await;
    detail.assert_ok().assert_json_count_at("data.findings", 2);
    let detail = detail.json();
    let findings = detail["data"]["findings"].as_array().unwrap();
    assert!(findings.iter().any(|finding| finding["lot_id"] == young["lot_id"] && finding["expected_limits"]["temperature_min"] == "4"));
    assert!(
        findings
            .iter()
            .any(|finding| finding["lot_id"] == old["lot_id"] && finding["expected_limits"]["temperature_min"] == "12")
    );
    for lot in [old, young] {
        let response = app
            .get(format!("/api/lots/{}/incidents", lot["lot_id"]))
            .token(&s.token)
            .await;
        response.assert_ok();
        assert!(
            response.json()["data"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == incident["id"])
        );
    }
    app.patch(format!("/api/incidents/{}", incident["id"]))
        .token(&s.token)
        .json(json!({"title":"Rewrite","description":"Rewrite"}))
        .await
        .assert_status(409);
    app.assert_database_count("manual_setpoints", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn manual_limits_inside_the_plan_do_not_create_false_incidents(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(json!({
            "limits":{"temperature_min":"13","temperature_max":"20","humidity_min":"70","humidity_max":"80"}
        }))
        .await
        .assert_ok();
    app.assert_database_count("incidents", 0).await;
    Ok(())
}

#[laravel::test]
async fn ending_a_manual_incident_preserves_its_management_status_and_actions(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let manual = apply(&app, &s).await;
    let all = app.get("/api/incidents").token(&s.token).await;
    all.assert_ok();
    let id = all.json()["data"][0]["id"].as_i64().unwrap();
    app.patch(format!("/api/incidents/{id}/management"))
        .token(&s.token)
        .json(json!({"status":"closed"}))
        .await
        .assert_ok()
        .assert_json_path("data.fact_status", "active");
    app.post(format!("/api/incidents/{id}/actions"))
        .token(&s.token)
        .json(json!({"description":"Anotado por el operador."}))
        .await
        .assert_ok();
    app.post(format!("/api/chambers/{}/manual-setpoint-withdrawals",s.chamber)).token(&s.token).json(json!({
        "command_id":str::uuid(),"expected_revision":manual["revision"],"manual_id":manual["state"]["active_manual_id"],"reason":"Volver al plan"
    })).await.assert_ok();
    app.get(format!("/api/incidents/{id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.fact_status", "ended")
        .assert_json_path("data.status", "closed")
        .assert_json_path("data.ended_on", "2026-12-08");
    app.get(format!("/api/incidents/{id}/actions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.description", "Anotado por el operador.");
    app.assert_database_count("incidents", 1).await;
    Ok(())
}

#[laravel::test]
async fn age_mismatch_incidents_follow_only_affected_portions_and_new_episodes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let young = receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let first = app
        .get(format!("/api/lots/{}/incidents", young["lot_id"]))
        .token(&s.token)
        .await;
    first
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.category", "setpoint_mismatch");
    let id = first.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("/api/lots/{}/incidents", old["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    current(&app, &s, s.chamber).await;
    current(&app, &s, s.chamber).await;
    app.assert_database_count("incidents", 1).await;
    let split = move_to(&app, &s, &young["portion_id"], s.other, "2").await;
    let detail = app.get(format!("/api/incidents/{id}")).token(&s.token).await;
    detail
        .assert_ok()
        .assert_json_count_at("data.findings", 1)
        .assert_json_path("data.findings.0.quantity", "3")
        .assert_json_path("data.findings.0.portion_id", split["remainder_portion_id"].clone());
    move_to(&app, &s, &old["portion_id"], s.terminal, "10").await;
    app.get(format!("/api/incidents/{id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.fact_status", "ended");
    receive(&app, &s, s.chamber, "2026-11-19", "4").await;
    let episodes = app
        .get(format!("/api/lots/{}/incidents", young["lot_id"]))
        .token(&s.token)
        .await;
    episodes
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.fact_status", "active")
        .assert_json_path("data.1.fact_status", "ended");
    Ok(())
}

#[laravel::test]
async fn movement_corrections_replace_location_and_quantity_and_keep_original_evidence(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let original_body = movement(s.other, "6");
    let move_path = format!("/api/lot-portions/{}/movements", lot["portion_id"]);
    let moved = app.post(&move_path).token(&s.token).json(original_body.clone()).await;
    moved.assert_ok();
    let id = moved.json()["operation_id"].as_i64().unwrap();
    let path = format!("/api/movements/{id}/revisions");
    let body = correction(0, Some(s.terminal), Some("2"));
    let corrected = app.post(&path).token(&s.token).json(body.clone()).await;
    corrected
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("status", "corrected");
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(corrected.json());
    assert_eq!(current(&app, &s, s.other).await["state"]["mode"], "empty");
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["reference_lot_id"],
        lot["lot_id"]
    );
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "8");
    app.post(&move_path)
        .token(&s.token)
        .json(original_body)
        .await
        .assert_ok()
        .assert_exact_json(moved.json());
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.actor_id", s.actor)
        .assert_json_path("data.0.quantity", "2");
    app.post(&path)
        .token(&s.token)
        .json(correction(0, None, None))
        .await
        .assert_status(409);
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE movement_revisions SET quantity = 999")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
    app.assert_database_count("movement_revisions", 1).await;
    app.assert_database_count("work_requests", 3).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn cancelling_a_mistaken_finalization_restores_quantity_and_current_reference(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let oldest = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let moved = move_to(&app, &s, &oldest["portion_id"], s.terminal, "10").await;
    apply(&app, &s).await;
    let path = format!("/api/movements/{}/revisions", moved["operation_id"]);
    let cancelled = app.post(&path).token(&s.token).json(correction(0, None, None)).await;
    cancelled.assert_ok().assert_json_path("status", "cancelled");
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["reference_lot_id"], oldest["lot_id"]);
    assert_eq!(state["state"]["applied"]["temperature_min"], "12");
    assert_eq!(state["state"]["mode"], "automatic");
    app.get(format!("/api/lots/{}", oldest["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", false)
        .assert_json_path("unfinished_quantity", "10");
    app.post(&path)
        .token(&s.token)
        .json(correction(1, Some(s.other), Some("3")))
        .await
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("previous_id", cancelled.json()["revision_id"].clone());
    app.get(format!("{path}?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("next_before", 2);
    app.get(format!("{path}?limit=1&before=2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.status", "cancelled")
        .assert_json_path("next_before", 1);
    app.get(format!("{path}?limit=1&before=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 0)
        .assert_json_path("data.0.quantity", "10")
        .assert_json_path("data.0.receipt", moved)
        .assert_json_path("next_before", Value::Null);
    Ok(())
}

#[laravel::test]
async fn corrections_with_descendants_require_the_expected_route_revision(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    move_to(&app, &s, &first["moved_portion_id"], s.terminal, "6").await;
    app.post(format!("/api/movements/{}/revisions", first["operation_id"]))
        .token(&s.token)
        .json(correction(0, None, None))
        .await
        .assert_status(409);
    app.assert_database_count("movement_revisions", 0).await;
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "4");
    Ok(())
}

#[laravel::test]
async fn lot_trace_includes_manual_conditions_for_non_governing_occupants_and_corrections(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let younger = receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    apply(&app, &s).await;
    let moved = move_to(&app, &s, &younger["portion_id"], s.other, "3").await;
    app.post(format!("/api/movements/{}/revisions", moved["operation_id"]))
        .token(&s.token)
        .json(correction(0, Some(s.terminal), Some("1")))
        .await
        .assert_ok();
    let path = format!("/api/lots/{}/trace", younger["lot_id"]);
    let trace = app.get(&path).token(&s.token).await;
    trace.assert_ok().assert_json_path("movement_time_precision", "day");
    let trace = trace.json();
    let operations = trace["operations"].as_array().unwrap();
    assert!(operations.iter().any(|op| op["kind"] == "manual"));
    assert!(
        operations
            .iter()
            .any(|op| op["kind"] == "move" && op["latest_movement_revision"]["status"] == "corrected")
    );
    assert!(operations.iter().any(|op| op["kind"] == "correct_movement"));
    assert!(
        trace["setpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|state| state["snapshot"]["mode"] == "manual" && state["quantity_present"] == "5")
    );
    let first = app.get(format!("{path}?limit=1")).token(&s.token).await;
    first
        .assert_ok()
        .assert_json_count_at("operations", 1)
        .assert_json_count_at("setpoints", 1);
    let page = first.json();
    app.get(format!(
        "{path}?limit=1&before_command={}&before_setpoint={}",
        page["next_before_command"], page["next_before_setpoint"]
    ))
    .token(&s.token)
    .await
    .assert_ok()
    .assert_json_count_at("operations", 1);
    Ok(())
}

#[laravel::test]
async fn corrections_require_permission_valid_fields_and_non_future_dates(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let path = format!("/api/movements/{}/revisions", moved["operation_id"]);
    let (_, read) = api_tokens::issue(s.actor, "Read only", false, false, false, 30).await?;
    app.post(&path).json(correction(0, None, None)).await.assert_status(401);
    app.post(&path)
        .token(&read)
        .json(correction(0, None, None))
        .await
        .assert_status(403);
    let mut invalid = correction(0, Some(s.other), Some("100"));
    app.post(&path)
        .token(&s.token)
        .json(invalid.clone())
        .await
        .assert_status(422);
    invalid["quantity"] = json!("5");
    invalid["occurred_on"] = json!("2027-01-01");
    app.post(&path).token(&s.token).json(invalid).await.assert_status(422);
    let mut spoofed = correction(0, None, None);
    spoofed["actor_id"] = json!(s.actor + 1);
    app.post(&path).token(&s.token).json(spoofed).await.assert_status(422);
    app.get(&path)
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    app.get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    app.assert_database_count("movement_revisions", 0).await;
    Ok(())
}

#[laravel::test]
async fn full_lot_cycle_preserves_both_chambers_setpoints_and_finishes_every_portion(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let split = move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    apply(&app, &s).await;
    app.post(format!("/api/chambers/{}/plan-revisions", s.chamber))
        .token(&s.token)
        .json(json!({
        "command_id":str::uuid(),"expected_revision":1,"reason":"Change occupied chamber plan","intervals":[
            {"plan_version_id":s.version,"starts_on":"2026-01-01","ends_on":"2026-12-08"},
            {"plan_version_id":s.next,"starts_on":"2026-12-08","ends_on":null}]}))
        .await
        .assert_ok();
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["applied"]["temperature_min"],
        "22"
    );
    assert_eq!(
        current(&app, &s, s.other).await["state"]["applied"]["temperature_min"],
        "12"
    );
    move_to(&app, &s, &split["remainder_portion_id"], s.terminal, "6").await;
    let other = current(&app, &s, s.other).await;
    app.post(format!("/api/chambers/{}/manual-setpoints", s.other))
        .token(&s.token)
        .json(manual(other["revision"].as_i64().unwrap(), "17"))
        .await
        .assert_ok();
    move_to(&app, &s, &split["moved_portion_id"], s.terminal, "4").await;
    for chamber in [s.chamber, s.other] {
        assert_eq!(current(&app, &s, chamber).await["state"]["mode"], "empty");
    }
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", true)
        .assert_json_path("unfinished_quantity", "0");
    let trace = app
        .get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .token(&s.token)
        .await;
    trace.assert_ok();
    let trace = trace.json();
    for temperature in ["12", "17", "22"] {
        assert!(
            trace["setpoints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["snapshot"]["applied"]["temperature_min"] == temperature)
        );
    }
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        let lot_id = lot["lot_id"].as_i64().unwrap();
        db::query!(
            "INSERT INTO chamber_setpoint_lots(history_id,lot_id,quantity)
            SELECT id,{lot_id},1 FROM chamber_setpoint_history WHERE participant_count = 0 LIMIT 1"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn corrections_reject_archived_destinations_without_changing_occupancy(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let path = format!("/api/movements/{}/revisions", moved["operation_id"]);
    let now = laravel::now();
    db::query!("UPDATE chambers SET archived_at = {now} WHERE id = {s.other}")
        .update()
        .await?;
    app.post(&path)
        .token(&s.token)
        .json(correction(0, Some(s.other), Some("3")))
        .await
        .assert_status(422);
    app.assert_database_count("movement_revisions", 0).await;
    let portions = app
        .get(format!("/api/lots/{}/portions", lot["lot_id"]))
        .token(&s.token)
        .await;
    portions.assert_ok().assert_json_count_at("data", 2);
    assert!(
        portions.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|portion| portion["chamber_id"] == s.other && portion["quantity"] == "6")
    );
    Ok(())
}

#[laravel::test]
async fn backdated_corrections_preserve_recorded_setpoints_and_use_today_for_current_control(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let mut input = legacy_reception(s.chamber, "2026-11-20", "10");
    input.occurred_on = "2026-12-01".parse()?;
    let lot = production::receive(s.actor, &input).await?;
    let mut body = movement(s.other, "6");
    body["occurred_on"] = json!("2026-12-02");
    let moved = app
        .post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(body)
        .await;
    moved.assert_ok();
    let before = app
        .get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .token(&s.token)
        .await;
    before.assert_ok();
    let mut body = correction(0, Some(s.terminal), Some("3"));
    body["occurred_on"] = json!("2026-12-03");
    let path = format!("/api/movements/{}/revisions", moved.json()["operation_id"]);
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.occurred_on", "2026-12-03");
    let after = app
        .get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .token(&s.token)
        .await;
    after.assert_ok();
    let after = after.json();
    let states = after["setpoints"].as_array().unwrap();
    for original in before.json()["setpoints"].as_array().unwrap() {
        assert!(states.contains(original));
    }
    assert!(
        states
            .iter()
            .any(|state| state["cause"] == "movement_corrected" && state["effective_on"] == "2026-12-08")
    );
    assert_eq!(current(&app, &s, s.other).await["state"]["mode"], "empty");
    Ok(())
}

#[laravel::test]
async fn replay_checks_descendant_dates_and_route_reads_require_authentication(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let mut input = legacy_reception(s.chamber, "2026-11-20", "10");
    input.occurred_on = "2026-12-01".parse()?;
    let lot = production::receive(s.actor, &input).await?;
    let mut body = movement(s.other, "6");
    body["occurred_on"] = json!("2026-12-02");
    let response = app
        .post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(body)
        .await;
    response.assert_ok();
    let first = response.json();
    let mut body = movement(s.terminal, "4");
    body["occurred_on"] = json!("2026-12-03");
    let response = app
        .post(format!("/api/lot-portions/{}/movements", first["moved_portion_id"]))
        .token(&s.token)
        .json(body)
        .await;
    response.assert_ok();
    let second = response.json();
    app.get(format!("/api/lots/{}/route", lot["lot_id"]))
        .await
        .assert_status(401);
    let before = route(&app, &s, &lot).await;
    let mut body = correction(0, Some(s.other), Some("6"));
    body["occurred_on"] = json!("2026-12-04");
    body["expected_route_revision"] = before["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, &lot).await, before);
    body["descendants"] = json!([descendant(&second, Some(s.terminal), Some("4"), Value::Null)]);
    body["descendants"][0]["definition"]["occurred_on"] = json!("2026-12-05");
    review_post(&app, &s, &path, &mut body).await;
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    let updated = route(&app, &s, &lot).await;
    assert_eq!(updated["movements"][0]["occurred_on"], "2026-12-04");
    assert_eq!(updated["movements"][1]["occurred_on"], "2026-12-05");
    Ok(())
}

#[laravel::test]
async fn database_rejects_an_ancestor_revision_that_leaves_descendants_on_superseded_inputs(
    app: Application,
) -> laravel::Result<()> {
    use app::actions::production_commands as commands;
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let before = route(&app, &s, &lot).await;
    let lot_id = lot["lot_id"].as_i64().unwrap();
    let input_id = lot["portion_id"].as_i64().unwrap();
    let movement_id = first["operation_id"].as_i64().unwrap();
    let rejected: laravel::Result<()> = db::transaction(async |_| {
        let on = "2026-12-08".parse()?;
        let command = commands::begin(str::uuid(),s.actor,"correct_movement",on,"Incomplete replay",&json!({})).await?;
        db::query!("INSERT INTO movement_revisions(movement_id,revision,command_id,status,destination_id,quantity,occurred_on,input_portion_id,root_command_id)
            VALUES ({movement_id},1,{command},'corrected',{s.other},7,{on},{input_id},{command})").insert().await?;
        db::query!("INSERT INTO portion_consumptions(portion_id,command_id) SELECT id,{command} FROM lot_portions p
            WHERE command_id = {movement_id} AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id = p.id)").insert().await?;
        db::query!("INSERT INTO lot_portions(lot_id,chamber_id,quantity,parent_id,command_id)
            VALUES ({lot_id},{s.other},7,{input_id},{command}),({lot_id},{s.chamber},3,{input_id},{command})").insert().await?;
        commands::seal(command,json!({})).await?;
        db::query!("SET CONSTRAINTS production_route_complete IMMEDIATE").statement().await?;
        Ok(())
    }).await;
    let error = rejected.expect_err("A partial replay must not commit");
    assert!(
        error.to_string().contains("Effective movements require coherent"),
        "Unexpected error: {error}"
    );
    assert_eq!(route(&app, &s, &lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    Ok(())
}

async fn route(app: &Application, s: &Setup, lot: &Value) -> Value {
    let response = app
        .get(format!("/api/lots/{}/route", lot["lot_id"]))
        .token(&s.token)
        .await;
    response.assert_ok();
    response.json()
}

fn descendant(moved: &Value, destination: Option<i64>, quantity: Option<&str>, input: Value) -> Value {
    json!({"movement_id":moved["operation_id"],"expected_revision":0,"input":input,
        "definition":{"status":if destination.is_some(){"corrected"}else{"cancelled"},
            "destination_id":destination,"quantity":quantity,"occurred_on":"2026-12-08"}})
}

async fn review_post(app: &Application, s: &Setup, path: &str, body: &mut Value) {
    let preview = app.post(path).token(&s.token).json(body.clone()).await;
    preview.assert_ok().assert_json_path("review_required", true);
    body["reviewed_changes"] = preview.json()["changes"].clone();
}

#[laravel::test]
async fn correcting_an_ancestor_replays_both_branches_and_preserves_original_receipts(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let second = move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let third = move_to(&app, &s, &first["remainder_portion_id"], s.terminal, "2").await;
    let mut body = correction(0, Some(s.other), Some("7"));
    body["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    review_post(&app, &s, &path, &mut body).await;
    let response = app.post(&path).token(&s.token).json(body.clone()).await;
    response.assert_ok();
    let result = response.json();
    assert_eq!(result["replayed_movements"].as_array().unwrap().len(), 3);
    let retry = app.post(&path).token(&s.token).json(body).await;
    retry.assert_ok();
    assert_eq!(retry.json(), result);
    let lot_id = lot["lot_id"].as_i64().unwrap();
    let totals = db::query!(
        "SELECT jsonb_object_agg(chamber_id,total) FROM (
        SELECT chamber_id,sum(quantity)::text AS total FROM effective_portion_stays
        WHERE lot_id = {lot_id} AND ends_on IS NULL GROUP BY chamber_id) s"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    assert_eq!(totals[s.chamber.to_string()], "1");
    assert_eq!(totals[s.other.to_string()], "3");
    assert_eq!(totals[s.terminal.to_string()], "6");
    for original in [&first, &second, &third] {
        let id = original["operation_id"].as_i64().unwrap();
        assert_eq!(
            db::query!("SELECT receipt FROM production_commands WHERE id = {id}")
                .scalar::<Value>()
                .await?,
            Some(original.clone())
        );
    }
    let revision = route(&app, &s, &lot).await;
    assert!(
        revision["movements"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["revision"] == 1)
    );
    app.assert_database_count("movement_revisions", 3).await;
    Ok(())
}

#[laravel::test]
async fn descendant_quantity_conflicts_roll_back_every_effect_and_allow_an_explicit_correction(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let second = move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let before = route(&app, &s, &lot).await;
    let mut body = correction(0, Some(s.other), Some("3"));
    body["expected_route_revision"] = before["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, &lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    body["descendants"] = json!([descendant(&second, Some(s.terminal), Some("2"), Value::Null)]);
    review_post(&app, &s, &path, &mut body).await;
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "8");
    Ok(())
}

#[laravel::test]
async fn cancelling_a_split_can_explicitly_reconnect_descendants_without_merging_provenance(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let second = move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let third = move_to(&app, &s, &first["remainder_portion_id"], s.terminal, "2").await;
    let mut body = correction(0, None, None);
    body["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    body["descendants"] = json!([
        descendant(
            &second,
            Some(s.terminal),
            Some("4"),
            json!({"movement_id":first["operation_id"],"branch":"restored"})
        ),
        descendant(
            &third,
            Some(s.terminal),
            Some("2"),
            json!({"movement_id":second["operation_id"],"branch":"remainder"})
        )
    ]);
    review_post(&app, &s, &path, &mut body).await;
    let response = app.post(&path).token(&s.token).json(body).await;
    response.assert_ok();
    assert_eq!(current(&app, &s, s.other).await["state"]["mode"], "empty");
    let result = response.json();
    let replayed = result["replayed_movements"].as_array().unwrap();
    assert_eq!(replayed[1]["input_portion_id"], replayed[0]["branches"]["restored"]);
    assert_eq!(replayed[2]["input_portion_id"], replayed[1]["branches"]["remainder"]);
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "4");
    Ok(())
}

#[laravel::test]
async fn replay_rejects_cycles_double_consumption_foreign_movements_and_stale_routes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let second = move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let third = move_to(&app, &s, &first["remainder_portion_id"], s.terminal, "2").await;
    let before = route(&app, &s, &lot).await;
    let mut body = correction(0, Some(s.other), Some("7"));
    body["expected_route_revision"] = before["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    body["descendants"] = json!([
        descendant(
            &second,
            Some(s.terminal),
            Some("4"),
            json!({"movement_id":third["operation_id"],"branch":"remainder"})
        ),
        descendant(
            &third,
            Some(s.terminal),
            Some("2"),
            json!({"movement_id":second["operation_id"],"branch":"remainder"})
        )
    ]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    body["descendants"] = json!([
        descendant(
            &second,
            Some(s.terminal),
            Some("4"),
            json!({"movement_id":first["operation_id"],"branch":"moved"})
        ),
        descendant(
            &third,
            Some(s.terminal),
            Some("2"),
            json!({"movement_id":first["operation_id"],"branch":"moved"})
        )
    ]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    let other_lot = receive(&app, &s, s.chamber, "2026-12-01", "1").await;
    let foreign = move_to(&app, &s, &other_lot["portion_id"], s.terminal, "1").await;
    body["descendants"] = json!([descendant(&foreign, None, None, Value::Null)]);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    body["descendants"] = json!([]);
    body["expected_route_revision"] = json!(1);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["expected_route_revision"] = before["route_revision"].clone();
    body["descendants"] = json!([descendant(&second, Some(s.terminal), Some("4"), Value::Null)]);
    body["descendants"][0]["expected_revision"] = json!(1);
    app.post(&path).token(&s.token).json(body).await.assert_status(409);
    assert_eq!(route(&app, &s, &lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    Ok(())
}

#[laravel::test]
async fn rebuilt_descendants_can_be_corrected_and_moved_again_using_their_current_inputs(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = move_to(&app, &s, &lot["portion_id"], s.other, "6").await;
    let second = move_to(&app, &s, &first["moved_portion_id"], s.terminal, "4").await;
    let mut body = correction(0, Some(s.other), Some("7"));
    body["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    let path = format!("/api/movements/{}/revisions", first["operation_id"]);
    review_post(&app, &s, &path, &mut body).await;
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    let response = app
        .post(format!("/api/movements/{}/revisions", second["operation_id"]))
        .token(&s.token)
        .json(correction(1, Some(s.terminal), Some("5")))
        .await;
    response.assert_ok();
    let remaining = response.json()["branches"]["remainder"].clone();
    move_to(&app, &s, &remaining, s.chamber, "1").await;
    let mut body = correction(1, Some(s.other), Some("8"));
    body["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    review_post(&app, &s, &path, &mut body).await;
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("unfinished_quantity", "5");
    let current = route(&app, &s, &lot).await;
    assert_eq!(current["movement_count"], 3);
    let child = current["movements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["movement_id"] == second["operation_id"])
        .unwrap();
    assert_eq!(child["revision"], 3);
    Ok(())
}
