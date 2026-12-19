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
    let mut missing = reception(&s, "2026-12-09");
    missing.as_object_mut().unwrap().remove("destination_id");
    app.post("/api/lots")
        .token(&s.token)
        .json(missing)
        .await
        .assert_status(422);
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
