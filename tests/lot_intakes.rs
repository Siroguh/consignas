#[path = "../database/migrations/2026_12_27_110000_deferred_distribution.rs"]
mod deferred_distribution;
#[path = "support/rules.rs"]
mod rules;
use app::actions::{api_tokens, chamber_control, chamber_plans, chambers, lot_intakes};
use laravel::{db, str, testing::prelude::*, time::Timestamp};
use serde_json::Value;

struct Setup {
    actor: i64,
    token: String,
    initial: i64,
    destination: i64,
    terminal: i64,
}

async fn setup(app: &Application, now: &str) -> laravel::Result<Setup> {
    app.travel_to(now.parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','Intake tests') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Intake tests", false, true, true, 365).await?;
    let initial = lot_intakes::initial_chamber().await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let terminal = db::query!("SELECT id FROM chambers WHERE kind='terminal' ORDER BY id LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok(Setup {
        actor,
        token,
        initial,
        destination,
        terminal,
    })
}

fn reception(s: &Setup, on: &str) -> Value {
    json!({"command_id":str::uuid(),"code":format!("INTAKE-{on}"),"quantity":"100",
        "occurred_on":on,"destination_id":s.destination,"reason":"Register intake"})
}

async fn receive(app: &Application, s: &Setup, on: &str) -> Value {
    let response = app.post("/api/lots").token(&s.token).json(reception(s, on)).await;
    response.assert_ok();
    response.json()
}

async fn location(lot: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT chamber_id FROM lot_portions p WHERE p.lot_id={lot}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn pending(app: &Application, s: &Setup, on: &str) -> Value {
    let mut body = reception(s, on);
    body.as_object_mut().unwrap().remove("destination_id");
    let response = app.post("/api/lots").token(&s.token).json(body.clone()).await;
    response
        .assert_ok()
        .assert_json_path("intake.status", "pending")
        .assert_json_path("intake.destination_id", Value::Null)
        .assert_json_path("intake.exit_on", Value::Null);
    app.post("/api/lots")
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    response.json()
}

fn distribution(revision: i64, on: &str, allocations: &[(i64, &str)]) -> Value {
    json!({"command_id":str::uuid(),"reason":"Reparto confirmado","occurred_on":on,
        "expected_route_revision":revision,"allocations":allocations.iter().map(|(id,qty)|json!({"destination_id":id,"quantity":qty})).collect::<Vec<_>>()})
}

async fn another(s: &Setup) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT id FROM chambers WHERE kind='chamber' AND id NOT IN ({s.initial},{s.destination})
        AND archived_at IS NULL ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

#[laravel::test]
async fn migration_preserves_existing_movements_and_only_executes_scheduled_departures(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T11:00:00Z").await?;
    let transferred = receive(&app, &s, "2026-11-01").await;
    let scheduled = receive(&app, &s, "2026-12-01").await;
    let scheduled_lot = scheduled["lot_id"].as_i64().unwrap();
    let other = another(&s).await?;
    app.patch(format!("/api/lots/{scheduled_lot}/intake")).token(&s.token).json(json!({
        "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":1,"destination_id":other,"reason":"Cambio de destino"}))
        .await.assert_ok();
    let trace = format!("/api/lots/{}/trace", transferred["lot_id"]);
    let before = app.get(&trace).token(&s.token).await.assert_ok().json();
    let history = format!("/api/lots/{scheduled_lot}/intake/revisions");
    let revisions = app.get(&history).token(&s.token).await.assert_ok().json();
    db::query!(
        "SET CONSTRAINTS ALL IMMEDIATE;
        ALTER TABLE lot_intakes ALTER COLUMN destination_id SET NOT NULL;
        ALTER TABLE lot_intake_revisions ALTER COLUMN destination_id SET NOT NULL;
        DROP FUNCTION valid_initial_distribution(bigint), initial_stay(bigint);
        SET CONSTRAINTS ALL DEFERRED"
    )
    .unprepared()
    .await?;
    db::transaction(async |tx| deferred_distribution::migrate(tx).await).await?;
    app.get(&trace)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_exact_json(before);
    app.get(&history)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_exact_json(revisions);
    let waiting = pending(&app, &s, "2026-12-02").await;
    app.travel_to("2026-12-20T11:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 1);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert_eq!(location(scheduled_lot).await?, other);
    assert_eq!(location(waiting["lot_id"].as_i64().unwrap()).await?, s.initial);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn salting_stays_fixed_until_distribution_and_the_destination_uses_the_real_age(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-01T10:00:00Z").await?;
    let limits = json!({"temperature_min":"1","temperature_max":"3","humidity_min":"80","humidity_max":"100"});
    let plan = json!({"title":"Plan de producción","reason":"Prueba de salado","steps":[
        {"name":"Salado","duration_days":15,"temperature_min":"1.0","temperature_max":"3","humidity_min":"80","humidity_max":"100","rules":rules::continuous("2")},
        {"name":"Postsalado","duration_days":null,"temperature_min":"3","temperature_max":"3","humidity_min":"80","humidity_max":"85","rules":rules::continuous("2")}
    ]});
    for id in [s.initial, s.destination] {
        let mut body = plan.clone();
        body["command_id"] = json!(str::uuid());
        app.post(format!("/api/chambers/{id}/plan"))
            .token(&s.token)
            .json(body)
            .await
            .assert_ok();
    }
    let received = pending(&app, &s, "2026-12-01").await;
    let first = &received["setpoint"]["state"];
    assert_eq!(first["mode"], "fixed");
    assert_eq!(first["applied"], limits);
    assert_eq!(first["nominal"], limits);
    for key in ["pending_since", "applied_at", "next_stage_on", "active_manual_id"] {
        assert!(first[key].is_null());
    }
    app.travel(23.days());
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let live = chamber_control::current(s.initial).await?;
    assert_eq!(live["state"], *first);
    assert_eq!(live["outside_plan"], false);
    let context = app::actions::deviation_context::build(s.initial, laravel::now().timestamp()).await?;
    assert_eq!(context.streams.len(), 2);
    for stream in context.streams.values() {
        assert_eq!(stream.rule.step_id, first["step_id"]);
        assert!(stream.open_at_end);
    }
    let path = format!("/api/chambers/{}", s.initial);
    app.get(format!("{path}/setpoint-confirmations/create?applied_on=2026-12-23"))
        .token(&s.token)
        .await
        .assert_invalid(&["chamber"]);
    for (route, mut body) in [
        (
            "setpoint-confirmations",
            json!({"applied_on":"2026-12-23","step_id":first["step_id"]}),
        ),
        ("manual-setpoints", json!({"limits":limits,"reason":"Manual"})),
        (
            "manual-setpoint-withdrawals",
            json!({"manual_id":1,"reason":"Retirada"}),
        ),
    ] {
        body["command_id"] = json!(str::uuid());
        body["expected_revision"] = live["revision"].clone();
        app.post(format!("{path}/{route}"))
            .token(&s.token)
            .json(body)
            .await
            .assert_invalid(&["chamber"]);
    }
    let id = app.get(format!("{path}/plan")).token(&s.token).await.assert_ok().json()["plan"]["id"].clone();
    let mut changed = plan;
    changed["steps"][0]["humidity_min"] = json!("90");
    changed["command_id"] = json!(str::uuid());
    changed["expected_revision"] = json!(1);
    app.post(format!("/api/plans/{id}/versions"))
        .token(&s.token)
        .json(changed)
        .await
        .assert_invalid(&["steps"]);
    app.assert_database_count("production_commands", 1).await;
    app.post(format!("/api/lot-portions/{}/distributions", received["portion_id"]))
        .token(&s.token)
        .json(distribution(1, "2026-12-24", &[(s.destination, "37")]))
        .await
        .assert_ok();
    let remaining = chamber_control::current(s.initial).await?;
    assert_eq!(remaining["state"]["mode"], "fixed");
    assert_eq!(remaining["state"]["applied"], limits);
    let arrival = chamber_control::current(s.destination).await?;
    assert_eq!(arrival["state"]["mode"], "pending");
    assert_eq!(arrival["state"]["nominal"]["humidity_max"], "85");
    Ok(())
}

#[laravel::test]
async fn unscheduled_intake_waits_for_a_real_distribution_and_preserves_every_piece(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-01T10:00:00Z").await?;
    let other = another(&s).await?;
    let received = pending(&app, &s, "2026-12-01").await;
    assert_eq!(received["setpoint"]["state"]["mode"], "fixed");
    let lot = received["lot_id"].as_i64().unwrap();
    let portion = received["portion_id"].as_i64().unwrap();
    assert_eq!(received["intake"]["pending_portion_id"], portion);
    app.travel_to("2026-12-24T11:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert!(!lot_intakes::transfer_due(lot).await?);
    assert_eq!(location(lot).await?, s.initial);
    assert!(!lot_intakes::blocks_archive(s.destination).await?);
    let path = format!("/api/lot-portions/{portion}/distributions");
    let body = distribution(1, "2026-12-18", &[(s.destination, "37"), (other, "52")]);
    let response = app.post(&path).token(&s.token).json(body.clone()).await;
    response
        .assert_ok()
        .assert_json_path("remaining_quantity", "11")
        .assert_json_path("intake.status", "partial")
        .assert_json_path("movements.0.quantity", "37")
        .assert_json_path("movements.1.quantity", "52");
    let saved = response.json();
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(saved.clone());
    let mut changed = body;
    changed["allocations"][0]["quantity"] = json!("36");
    app.post(&path).token(&s.token).json(changed).await.assert_status(409);
    let rest = saved["remainder_portion_id"].as_i64().unwrap();
    assert_eq!(saved["intake"]["pending_portion_id"], rest);
    assert!(saved["intake"]["exit_on"].is_null());
    assert_eq!(saved["route_revision"], 3);
    for (room, quantity) in [(s.initial, "11"), (s.destination, "37"), (other, "52")] {
        let control = chamber_control::load(room).await?;
        assert_eq!(control.reference_lot_id, Some(lot));
        assert_eq!(control.snapshot.unwrap()["participants"][0]["quantity"], quantity);
    }
    let occupancy = app.get("/api/occupancy").token(&s.token).await;
    occupancy
        .assert_ok()
        .assert_json_path("quantity", "100")
        .assert_json_path("lot_count", 1);
    for room in occupancy.json()["chambers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["quantity"] != "0")
    {
        assert_eq!(room["lots"][0]["intake"].is_object(), room["id"] == s.initial);
    }
    app.post(format!("/api/lot-portions/{rest}/distributions"))
        .token(&s.token)
        .json(distribution(3, "2026-12-20", &[(s.destination, "11")]))
        .await
        .assert_ok()
        .assert_json_path("intake.status", "transferred")
        .assert_json_path("intake.exit_on", "2026-12-20")
        .assert_json_path("intake.pending_portion_id", Value::Null)
        .assert_json_path("remaining_quantity", "0");
    assert_eq!(chamber_control::load(s.initial).await?.reference_lot_id, None);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    app.assert_database_count("lot_intake_transfers", 0).await;
    app.get(format!("/api/lots/{lot}/route"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("movement_count", 3)
        .assert_json_path("movements.0.occurred_on", "2026-12-18")
        .assert_json_path("movements.1.destination_id", other);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn two_operators_cannot_overwrite_a_route_after_a_different_branch_moves(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-24T11:00:00Z").await?;
    let received = pending(&app, &s, "2026-12-01").await;
    let other = another(&s).await?;
    let split = app
        .post(format!("/api/lot-portions/{}/distributions", received["portion_id"]))
        .token(&s.token)
        .json(distribution(1, "2026-12-16", &[(s.destination, "30")]))
        .await;
    split.assert_ok();
    let stock = split.json();
    let path = format!("/api/lot-portions/{}/distributions", stock["remainder_portion_id"]);
    let mut next = distribution(2, "2026-12-18", &[(s.destination, "30"), (other, "40")]);
    let (_, second) = api_tokens::issue(s.actor, "Second operator", false, true, true, 365).await?;
    app.post(format!(
        "/api/lot-portions/{}/distributions",
        stock["movements"][0]["moved_portion_id"]
    ))
    .token(&second)
    .json(distribution(2, "2026-12-17", &[(other, "30")]))
    .await
    .assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(next.clone())
        .await
        .assert_status(409);
    app.assert_database_count("portion_consumptions", 2).await;
    next["expected_route_revision"] = json!(3);
    app.post(&path)
        .token(&s.token)
        .json(next)
        .await
        .assert_ok()
        .assert_json_path("remaining_quantity", "0");
    assert_eq!(
        chamber_control::load(other).await?.snapshot.unwrap()["participants"][0]["quantity"],
        "70"
    );
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn distribution_rejects_invalid_or_stale_allocations_without_partial_writes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-20T11:00:00Z").await?;
    let received = pending(&app, &s, "2026-12-01").await;
    let portion = received["portion_id"].as_i64().unwrap();
    let path = format!("/api/lot-portions/{portion}/distributions");
    let other = another(&s).await?;
    let one = [(s.destination, "100")];
    let on = "2026-12-16";
    let body = distribution(1, on, &one);
    app.post(&path).json(body.clone()).await.assert_status(401);
    let (_, readonly) = api_tokens::issue(s.actor, "reader", false, true, false, 365).await?;
    app.post(&path)
        .token(&readonly)
        .json(body.clone())
        .await
        .assert_status(403);
    app.post(&path)
        .token(&s.token)
        .json(distribution(2, on, &one))
        .await
        .assert_status(409);
    for invalid in [
        distribution(1, on, &[]),
        distribution(1, "2026-12-15", &one),
        distribution(1, "2026-12-21", &one),
        distribution(1, on, &[(s.initial, "1")]),
        distribution(1, on, &[(other, "20"), (s.terminal, "10")]),
        distribution(1, on, &[(other, "55"), (s.destination, "46")]),
        distribution(1, on, &[(other, "33"), (other, "5")]),
        distribution(1, on, &[(s.destination, "1"), (other, "0")]),
        distribution(1, on, &[(other, "1.5")]),
    ] {
        app.post(&path).token(&s.token).json(invalid).await.assert_status(422);
    }
    app.assert_database_count("portion_consumptions", 0).await;
    app.assert_database_count("lot_portions", 1).await;
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(distribution(2, on, &one))
        .await
        .assert_status(409);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn full_distribution_resolves_salting_ties_without_asking_and_rolls_back_invalid_choices(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-24T11:00:00Z").await?;
    let other = another(&s).await?;
    let received = pending(&app, &s, "2026-11-30").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let portion = received["portion_id"].as_i64().unwrap();
    let next = pending(&app, &s, "2026-12-01").await;
    let mut body = reception(&s, "2026-12-01");
    body["code"] = json!("Misma antigüedad");
    body["destination_id"] = Value::Null;
    let tied = app.post("/api/lots").token(&s.token).json(body).await;
    tied.assert_ok();
    let choice = next["lot_id"].clone();
    app.get(format!("/api/lot-portions/{portion}/departure-reference-choices"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_exact_json(json!([]));
    let path = format!("/api/lot-portions/{portion}/distributions");
    let split = distribution(1, "2026-12-18", &[(s.destination, "30"), (other, "70")]);
    let mut invalid = split.clone();
    invalid["next_reference_lot_id"] = tied.json()["lot_id"].clone();
    app.post(&path).token(&s.token).json(invalid).await.assert_status(422);
    app.assert_database_count("portion_consumptions", 0).await;
    app.assert_database_count("lot_portions", 3).await;
    app.assert_database_count("production_commands", 3).await;
    assert_eq!(chamber_control::load(s.initial).await?.reference_lot_id, Some(lot));
    let saved = app.post(&path).token(&s.token).json(split).await;
    saved.assert_ok().assert_json_path("intake.status", "transferred");
    assert_eq!(
        chamber_control::load(s.initial).await?.reference_lot_id,
        choice.as_i64()
    );
    let trace = app.get(format!("/api/lots/{lot}/trace")).token(&s.token).await;
    trace
        .assert_ok()
        .assert_json_path("operations.2.kind", "distribute")
        .assert_json_path("operations.2.receipt", saved.json());
    let root = saved.json()["operation_id"].clone();
    assert!(
        trace.json()["setpoints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|point| point["command_id"] == root
                && point["chamber_id"] == s.initial
                && point["snapshot"]["reference_lot_id"] == choice)
    );
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn correcting_or_cancelling_a_distribution_restores_the_pending_portion(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-24T11:00:00Z").await?;
    let received = pending(&app, &s, "2026-12-01").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let portion = received["portion_id"].as_i64().unwrap();
    let path = format!("/api/lot-portions/{portion}/distributions");
    let saved = app
        .post(&path)
        .token(&s.token)
        .json(distribution(1, "2026-12-18", &[(s.destination, "100")]))
        .await;
    saved.assert_ok();
    let movement = format!("/api/movements/{}", saved.json()["movements"][0]["operation_id"]);
    let mut change = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":2,"reason":"Corregir salida","occurred_on":"2026-12-15"});
    app.patch(&movement)
        .token(&s.token)
        .json(change.clone())
        .await
        .assert_status(422);
    change["occurred_on"] = json!("2026-12-16");
    change["destination_id"] = json!(s.terminal);
    app.patch(&movement)
        .token(&s.token)
        .json(change.clone())
        .await
        .assert_status(422);
    change["destination_id"] = json!(s.destination);
    change["quantity"] = json!("70");
    app.patch(&movement).token(&s.token).json(change).await.assert_ok();
    let intake = format!("/api/lots/{lot}");
    app.get(&intake)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("intake.status", "partial");
    app.patch(&movement)
        .token(&s.token)
        .json(
            json!({"command_id":str::uuid(),"expected_revision":1,"expected_route_revision":3,
        "status":"cancelled","reason":"Anular salida"}),
        )
        .await
        .assert_ok();
    let restored = app.get(&intake).token(&s.token).await;
    restored
        .assert_ok()
        .assert_json_path("intake.status", "pending")
        .assert_json_path("intake.exit_on", Value::Null);
    let current = restored.json()["intake"]["pending_portion_id"].as_i64().unwrap();
    assert_ne!(current, portion);
    app.post(format!("/api/lot-portions/{current}/distributions"))
        .token(&s.token)
        .json(distribution(4, "2026-12-20", &[(s.destination, "100")]))
        .await
        .assert_ok()
        .assert_json_path("intake.status", "transferred");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn initial_stay_restrictions_do_not_apply_to_a_later_return_to_102(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-24T11:00:00Z").await?;
    let received = pending(&app, &s, "2026-12-01").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let portion = received["portion_id"].as_i64().unwrap();
    let move_to = |destination: i64, on: &str| json!({"command_id":str::uuid(),"destination_id":destination,"quantity":"100","occurred_on":on,"reason":"Traslado"});
    let path = format!("/api/lot-portions/{portion}/movements");
    for invalid in [move_to(s.terminal, "2026-12-16"), move_to(s.destination, "2026-12-15")] {
        app.post(&path).token(&s.token).json(invalid).await.assert_status(422);
    }
    let moved = app
        .post(&path)
        .token(&s.token)
        .json(move_to(s.destination, "2026-12-16"))
        .await;
    moved.assert_ok();
    let returned = app
        .post(format!(
            "/api/lot-portions/{}/movements",
            moved.json()["moved_portion_id"]
        ))
        .token(&s.token)
        .json(move_to(s.initial, "2026-12-17"))
        .await;
    returned.assert_ok();
    app.get(format!("/api/lots/{lot}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("intake.status", "transferred")
        .assert_json_path("intake.pending_portion_id", Value::Null)
        .assert_json_path("intake.exit_on", "2026-12-16");
    app.post(format!(
        "/api/lot-portions/{}/movements",
        returned.json()["moved_portion_id"]
    ))
    .token(&s.token)
    .json(move_to(s.terminal, "2026-12-18"))
    .await
    .assert_ok();
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn actual_distribution_survives_date_and_quantity_corrections(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-24T11:00:00Z").await?;
    let received = pending(&app, &s, "2026-12-01").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let portion = received["portion_id"].as_i64().unwrap();
    let other = another(&s).await?;
    let patch = |date: &str, revision: i64, route: i64| {
        json!({"command_id":str::uuid(),"received_on":date,"expected_revision":revision,
        "expected_route_revision":route,"reason":"Fecha de entrada"})
    };
    let intake = format!("/api/lots/{lot}/intake");
    let corrected = app.patch(&intake).token(&s.token).json(patch("2026-12-02", 0, 1)).await;
    corrected
        .assert_ok()
        .assert_json_path("data.status", "pending")
        .assert_json_path("data.destination_id", Value::Null);
    let path = format!("/api/lot-portions/{portion}/distributions");
    let saved = app
        .post(&path)
        .token(&s.token)
        .json(distribution(2, "2026-12-18", &[(other, "35"), (s.destination, "65")]))
        .await;
    saved.assert_ok();
    app.patch(&intake)
        .token(&s.token)
        .json(patch("2026-12-04", 1, 4))
        .await
        .assert_status(422);
    app.patch(&intake)
        .token(&s.token)
        .json(patch("2026-12-03", 1, 4))
        .await
        .assert_ok()
        .assert_json_path("data.exit_on", "2026-12-18");
    let mut resize = json!({"command_id":str::uuid(),"reason":"Recuento","expected_revision":2,"expected_route_revision":5,"initial_quantity":"110"});
    let path = format!("/api/lots/{lot}/quantity");
    let preview = app.patch(&path).token(&s.token).json(resize.clone()).await;
    preview
        .assert_ok()
        .assert_json_path("changes.movements.0.after.quantity", "35")
        .assert_json_path("changes.movements.1.after.quantity", "75");
    resize["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(&path).token(&s.token).json(resize).await.assert_ok();
    app.get(format!("/api/lots/{lot}"))
        .token(&s.token)
        .await
        .assert_json_path("unfinished_quantity", "110")
        .assert_json_path("intake.status", "transferred");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn new_intakes_force_102_and_preserve_the_entire_lot_at_days_14_15_and_16(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-03T11:00:00Z").await?;
    let mut body = reception(&s, "2026-12-03");
    body["quantity"] = json!("9007199254740993");
    let response = app.post("/api/lots").token(&s.token).json(body.clone()).await;
    response
        .assert_ok()
        .assert_json_path("intake.received_on", "2026-12-03")
        .assert_json_path("intake.due_on", "2026-12-18")
        .assert_json_path("intake.exit_on", "2026-12-18")
        .assert_json_path("intake.destination_entered_on", "2026-12-18");
    let receipt = response.json();
    let lot = receipt["lot_id"].as_i64().unwrap();
    app.travel_to("2026-12-17T22:59:59Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert_eq!(location(lot).await?, s.initial);
    app.travel_to("2026-12-17T23:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 1);
    assert_eq!(location(lot).await?, s.destination);
    let facts = db::query!(
        "SELECT jsonb_build_object('quantity',m.quantity::text,'on',m.occurred_on,
        'destination',m.destination_id,'created_on',l.created_on,'actor',c.actor_id)
        FROM effective_movements m JOIN effective_lots l ON l.id=m.lot_id
        JOIN production_commands c ON c.id=m.command_id WHERE m.lot_id={lot}"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    assert_eq!(facts["quantity"], "9007199254740993");
    assert_eq!(facts["on"], "2026-12-18");
    assert_eq!(facts["created_on"], "2026-12-03");
    assert_eq!(facts["destination"], s.destination);
    assert_eq!(facts["actor"], chamber_control::system_actor().await?);
    app.travel_to("2026-12-19T11:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    app.post("/api/lots")
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(receipt);
    app.assert_database_count("lot_intakes", 1).await;
    app.assert_database_count("lot_intake_transfers", 1).await;
    app.assert_database_count("lot_portions", 2).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn calendar_days_cross_spring_dst_at_madrid_midnight(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-03-19T10:00:00Z").await?;
    let lot = receive(&app, &s, "2026-03-19").await["lot_id"].as_i64().unwrap();
    app.travel_to("2026-04-02T21:59:59Z".parse::<Timestamp>()?);
    assert!(!lot_intakes::transfer_due(lot).await?);
    app.travel_to("2026-04-02T22:00:00Z".parse::<Timestamp>()?);
    assert!(lot_intakes::transfer_due(lot).await?);
    assert_eq!(lot_intakes::snapshot(lot).await?.unwrap()["due_on"], "2026-04-03");
    assert_eq!(location(lot).await?, s.destination);
    Ok(())
}

#[laravel::test]
async fn calendar_days_cross_autumn_dst_without_an_hour_early_transfer(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-10-15T10:00:00Z").await?;
    let lot = receive(&app, &s, "2026-10-15").await["lot_id"].as_i64().unwrap();
    app.travel_to("2026-10-29T22:59:59Z".parse::<Timestamp>()?);
    assert!(!lot_intakes::transfer_due(lot).await?);
    app.travel_to("2026-10-29T23:00:00Z".parse::<Timestamp>()?);
    assert!(lot_intakes::transfer_due(lot).await?);
    assert_eq!(lot_intakes::snapshot(lot).await?.unwrap()["due_on"], "2026-10-30");
    Ok(())
}

#[laravel::test]
async fn interleaved_backdated_intakes_and_transfers_keep_effective_dates_and_recording_evidence(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-09T11:00:00Z").await?;
    for (received, due) in [
        ("2026-10-08", "2026-10-23"),
        ("2026-10-15", "2026-10-30"),
        ("2026-11-05", "2026-11-20"),
    ] {
        let lot = receive(&app, &s, received).await["lot_id"].as_i64().unwrap();
        assert_eq!(lot_intakes::sync_due().await?, 0);
        assert_eq!(location(lot).await?, s.destination);
        let facts = db::query!("SELECT jsonb_build_object('received',r.occurred_on,'moved',m.occurred_on,
            'recorded',to_char(m.recorded_at AT TIME ZONE 'UTC','YYYY-MM-DD'))
            FROM lots l JOIN production_commands r ON r.id=l.command_id
            JOIN lot_intake_transfers t ON t.lot_id=l.id JOIN production_commands m ON m.id=t.command_id WHERE l.id={lot}")
            .scalar::<Value>().await?.unwrap();
        assert_eq!(facts["received"], received);
        assert_eq!(facts["moved"], due);
        assert_eq!(facts["recorded"], "2026-12-09");
    }
    assert_eq!(lot_intakes::sync_due().await?, 0);
    app.assert_database_count("lot_intake_transfers", 3).await;
    app.assert_database_count("lot_portions", 6).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn automatic_reference_ties_keep_the_selection_policy_without_authorship(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-11-06T11:00:00Z").await?;
    let first = receive(&app, &s, "2026-11-01").await["lot_id"].as_i64().unwrap();
    let second = receive(&app, &s, "2026-11-05").await["lot_id"].as_i64().unwrap();
    let third = receive(&app, &s, "2026-11-05").await["lot_id"].as_i64().unwrap();
    app.travel_to("2026-11-16T11:00:00Z".parse::<Timestamp>()?);
    assert!(lot_intakes::transfer_due(first).await?);
    assert_eq!(
        chamber_control::load(s.initial).await?.reference_lot_id,
        Some(second.min(third))
    );
    let evidence = db::query!("SELECT payload FROM production_commands c JOIN lot_intake_transfers t ON t.command_id=c.id WHERE t.lot_id={first}")
        .scalar::<Value>().await?.unwrap();
    assert_eq!(evidence["reference_policy"], "retain-oldest-otherwise-lowest-lot-id");
    assert!(evidence.get("actor_id").is_none());
    app.travel_to("2026-11-20T11:00:00Z".parse::<Timestamp>()?);
    assert_eq!(lot_intakes::sync_due().await?, 2);
    assert_eq!(lot_intakes::sync_due().await?, 0);
    Ok(())
}

#[laravel::test]
async fn intake_contract_rejects_free_initial_locations_dates_and_manual_initial_exits(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-09T11:00:00Z").await?;
    app.post("/api/lots")
        .json(reception(&s, "2026-12-09"))
        .await
        .assert_status(401);
    let (_, readonly) = api_tokens::issue(s.actor, "Read only", false, true, false, 365).await?;
    app.post("/api/lots")
        .token(&readonly)
        .json(reception(&s, "2026-12-09"))
        .await
        .assert_status(403);
    for (field, value) in [
        ("chamber_id", json!(s.destination)),
        ("created_on", json!("2026-12-08")),
        ("occurred_on", json!("2026-12-10")),
        ("destination_id", json!(s.initial)),
        ("destination_id", json!(s.terminal)),
        ("quantity", json!("10.5")),
        ("exit_on", json!("2026-12-24")),
    ] {
        let mut body = reception(&s, "2026-12-09");
        body[field] = value;
        app.post("/api/lots")
            .token(&s.token)
            .json(body)
            .await
            .assert_status(422);
    }
    app.assert_database_count("lots", 0).await;
    let lot = receive(&app, &s, "2026-12-09").await;
    let portion = lot["portion_id"].as_i64().unwrap();
    app.post(format!("/api/lot-portions/{portion}/movements"))
        .token(&s.token)
        .json(
            json!({"command_id":str::uuid(),"destination_id":s.destination,"quantity":"100",
            "occurred_on":"2026-12-09","reason":"Attempt early exit"}),
        )
        .await
        .assert_status(422);
    assert!(lot_intakes::blocks_archive(s.initial).await?);
    assert!(lot_intakes::blocks_archive(s.destination).await?);
    Ok(())
}

#[laravel::test]
async fn idempotency_rejects_a_changed_destination_without_creating_another_intake(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-09T11:00:00Z").await?;
    let mut body = reception(&s, "2026-12-09");
    app.post("/api/lots")
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok();
    body["destination_id"] = json!(s.initial);
    app.post("/api/lots")
        .token(&s.token)
        .json(body)
        .await
        .assert_status(409);
    app.assert_database_count("lot_intakes", 1).await;
    Ok(())
}

#[laravel::test]
async fn intakes_reject_storage_and_archived_destinations_and_protect_pending_chambers(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-09T11:00:00Z").await?;
    let storage = chambers::register(
        s.actor,
        &chambers::Registration {
            command_id: str::uuid(),
            code: "intake-storage".into(),
            name: "Storage".into(),
            kind: "storage".into(),
            reason: "Test storage".into(),
        },
    )
    .await?;
    let mut body = reception(&s, "2026-12-09");
    body["destination_id"] = storage["id"].clone();
    app.post("/api/lots")
        .token(&s.token)
        .json(body)
        .await
        .assert_status(422);
    let archive = |revision| chambers::Command {
        command_id: str::uuid(),
        expected_revision: revision,
        reason: "Archive fixture".into(),
    };
    assert!(chambers::archive(s.initial, s.actor, &archive(0)).await.is_err());
    chambers::archive(s.destination, s.actor, &archive(0)).await?;
    app.post("/api/lots")
        .token(&s.token)
        .json(reception(&s, "2026-12-09"))
        .await
        .assert_status(422);
    chambers::restore(s.destination, s.actor, &archive(1)).await?;
    receive(&app, &s, "2026-12-09").await;
    assert!(chambers::archive(s.destination, s.actor, &archive(2)).await.is_err());
    app.assert_database_count("lot_intakes", 1).await;
    Ok(())
}

#[laravel::test]
async fn destination_uses_its_current_plan_and_retained_age_without_retroactive_activation(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-09T11:00:00Z").await?;
    let lot = receive(&app, &s, "2026-11-05").await["lot_id"].as_i64().unwrap();
    let plan = app
        .post("/api/plans")
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"code":"intake-plan","name":"Intake plan","reason":"Test"}))
        .await;
    plan.assert_ok();
    let plan = plan.json()["id"].as_i64().unwrap();
    app.post(format!("/api/plans/{plan}/versions")).token(&s.token).json(json!({
        "command_id":str::uuid(),"expected_revision":0,"title":"First","reason":"Test",
        "steps":[
            {"name":"Young","duration_days":2,"temperature_min":"1","temperature_max":"3","humidity_min":"70","humidity_max":"80","rules":rules::continuous("8")},
            {"name":"Mature","duration_days":null,"temperature_min":"10","temperature_max":"12","humidity_min":"70","humidity_max":"80","rules":rules::continuous("8")}
        ]})).await.assert_ok();
    app.post(format!("/api/chambers/{}/plan", s.destination))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"source_plan_id":plan,"reason":"Publish current destination plan"}))
        .await
        .assert_ok();
    assert!(
        chamber_plans::resolve_at(s.destination, chamber_plans::instant("2026-11-20".parse()?)?)
            .await?
            .plan_version_id
            .is_none()
    );
    assert!(!lot_intakes::transfer_due(lot).await?);
    let state = chamber_control::current(s.destination).await?;
    assert_eq!(state["state"]["nominal"]["temperature_min"], "10");
    assert_eq!(state["state"]["reference_created_on"], "2026-11-05");
    assert_eq!(lot_intakes::snapshot(lot).await?.unwrap()["due_on"], "2026-11-20");
    assert!(
        chamber_plans::resolve_at(s.destination, chamber_plans::instant("2026-11-20".parse()?)?)
            .await?
            .plan_version_id
            .is_none()
    );
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}
