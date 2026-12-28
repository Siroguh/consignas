#[path = "support/rules.rs"]
mod rules;
use app::actions::{
    chamber_control, chamber_plans, deviation_context, deviation_processing, lot_intakes, manual_setpoints,
    plan_stages, plans, production,
};
use laravel::testing::InteractsWithDatabase;
use laravel::{db, prelude::*, str, testing::MakesHttpRequests, time::Timestamp};
use serde_json::json;

struct Setup {
    actor: i64,
    initial: i64,
    destination: i64,
    version: i64,
}

async fn confirm_destination(s: &Setup) -> laravel::Result<()> {
    use app::actions::setpoint_confirmations::{Confirmation, confirm};
    let current = chamber_control::current(s.destination).await?;
    confirm(
        s.destination,
        s.actor,
        Confirmation {
            command_id: str::uuid(),
            expected_revision: current["revision"].as_i64().unwrap(),
            step_id: current["state"]["step_id"].as_i64().unwrap(),
            applied_on: serde_json::from_value(current["on"].clone())?,
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn non_reference_lot_stage_change_ends_its_mismatch(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-01T10:00:00Z").await?;
    app.travel_to("2026-12-14T10:00:00Z".parse::<Timestamp>()?);
    receive(&s, "REFERENCE-PHASE-FIVE", "2026-10-15", "10").await?;
    confirm_destination(&s).await?;
    let younger = receive(&s, "YOUNGER-PHASE-FOUR", "2026-10-22", "10").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let incident=db::query!("SELECT DISTINCT i.id FROM incidents i JOIN incident_revisions r ON r.incident_id=i.id
        JOIN incident_lots l ON l.revision_id=r.id WHERE i.chamber_id={s.destination} AND i.category='setpoint_mismatch' AND l.lot_id={younger}")
        .scalar::<i64>().await?.unwrap();
    let before = chamber_control::current(s.destination).await?;
    app.travel_to("2026-12-21T10:00:00Z".parse::<Timestamp>()?);
    chamber_control::refresh_all().await?;
    let after = chamber_control::current(s.destination).await?;
    assert_ne!(before["revision"], after["revision"]);
    let natural = plan_stages::resolve(s.version, "2026-10-22".parse()?, "2026-12-21".parse()?).await?;
    assert_eq!(chamber_control::limits(&natural.definition), after["state"]["applied"]);
    let status = db::query!(
        "SELECT fact_status FROM incident_revisions WHERE incident_id={incident} ORDER BY revision DESC LIMIT 1"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert_eq!(status, "ended");
    Ok(())
}

#[laravel::test]
async fn correcting_a_pending_intake_to_past_never_records_hybrid_age_route_incidents(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T00:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let corrected = receive(&s, "PENDING-TO-HISTORICAL", "2026-12-05", "10").await?;
    let current = receive(&s, "REALLY-STILL-IN-102", "2026-12-09", "10").await?;
    let before = db::query!("SELECT count(*) FROM incidents WHERE chamber_id={s.initial}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(before, 0);
    let (_, token) = app::actions::api_tokens::issue(s.actor, "Investigation", true, true, true, 30).await?;
    app.patch(format!("/api/lots/{corrected}/intake"))
        .token(&token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":1,
            "received_on":"2026-10-15","reason":"Correct the historical reception"
        }))
        .await
        .assert_ok();
    let state = chamber_control::current(s.initial).await?;
    assert_eq!(state["state"]["reference_lot_id"], current);
    let ghosts = db::query!("SELECT count(*) FROM incidents WHERE chamber_id={s.initial}")
        .scalar::<i64>()
        .await?;
    assert_eq!(ghosts, Some(0));
    Ok(())
}

#[laravel::test]
async fn cancelling_finalization_cannot_restore_stock_into_an_archived_chamber(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T00:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let lot = receive(&s, "FINISHED-THEN-ARCHIVED", "2026-11-12", "10").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let portion = db::query!(
        "SELECT p.id FROM lot_portions p WHERE p.lot_id={lot} AND p.chamber_id={s.destination}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let terminal = db::query!("SELECT id FROM chambers WHERE kind='terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let finished = production::move_portion(
        portion,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "10".into(),
            destination_id: terminal,
            occurred_on: "2026-12-10".parse()?,
            next_reference_lot_id: None,
            reason: "Finish this lot".into(),
        },
    )
    .await?;
    app::actions::chambers::archive(
        s.destination,
        s.actor,
        &app::actions::chambers::Command {
            command_id: str::uuid(),
            expected_revision: 0,
            reason: "Archive the now empty chamber".into(),
        },
    )
    .await?;
    let (_, token) = app::actions::api_tokens::issue(s.actor, "Investigation", true, true, true, 30).await?;
    let revision = app::actions::movement_replay::route_revision(lot).await?;
    app.patch(format!("/api/movements/{}", finished["operation_id"]))
        .token(&token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":revision,
            "status":"cancelled","reason":"Correct the mistaken finalization"
        }))
        .await
        .assert_status(422);
    let archived_occupied=db::query!("SELECT EXISTS(SELECT 1 FROM lot_portions p JOIN chambers c ON c.id=p.chamber_id
        WHERE p.lot_id={lot} AND c.archived_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id))")
        .scalar::<bool>().await?.unwrap();
    assert!(!archived_occupied);
    Ok(())
}

#[laravel::test]
async fn administrative_registration_timing_preserves_pre_edit_plan_definition(
    app: Application,
) -> laravel::Result<()> {
    let timely = setup(&app, "2026-12-01T10:00:00Z").await?;
    let timely_plan = db::query!("SELECT plan_id FROM plan_versions WHERE id={timely.version}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let copied = plans::copy_to_chamber(
        other,
        timely_plan,
        timely.actor,
        str::uuid(),
        "Identical starting definition",
    )
    .await?;
    let late = Setup {
        actor: timely.actor,
        initial: timely.initial,
        destination: other,
        version: copied["id"].as_i64().unwrap(),
    };
    let late_plan = copied["plan_id"].as_i64().unwrap();
    app.travel_to("2026-12-02T10:00:00Z".parse::<Timestamp>()?);
    receive(&timely, "EARLIER-ADMINISTRATION", "2026-11-12", "10").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    app.travel_to("2026-12-05T10:00:00Z".parse::<Timestamp>()?);
    for (plan, expected_revision) in [(timely_plan, 2), (late_plan, 2)] {
        let changed = plans::publish(plan,timely.actor,&plans::Publication {
            command_id:str::uuid(),expected_revision:1,title:"Changed conditions".into(),reason:"New requirement on December 5".into(),
            steps:serde_json::from_value(json!([{"name":"Replacement","duration_days":null,"temperature_min":"20","temperature_max":"20","humidity_min":"80","humidity_max":"85","rules":rules::continuous("8")}]))?
        }).await?;
        assert_eq!(plans::snapshot(plan, changed).await?["revision"], expected_revision);
    }
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    receive(&late, "LATER-ADMINISTRATION", "2026-11-12", "10").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    for (chamber, expected) in [(timely.destination, "3"), (late.destination, "3")] {
        let historical = chamber_plans::resolve_at(chamber, chamber_plans::instant("2026-12-02".parse()?)?)
            .await?
            .plan_version_id
            .unwrap();
        let definition = plan_stages::resolve(historical, "2026-11-12".parse()?, "2026-12-02".parse()?).await?;
        assert_eq!(definition.definition["temperature_min"], expected);
    }
    Ok(())
}

async fn setup(app: &Application, activated: &str) -> laravel::Result<Setup> {
    app.travel_to(activated.parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','Late intake investigation') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let initial = lot_intakes::initial_chamber().await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-407'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let steps = serde_json::from_value(json!([
        {"name":"Paso 1","duration_days":15,"temperature_min":"1","temperature_max":"3","humidity_min":"80","humidity_max":"100","rules":rules::continuous("8")},
        {"name":"Paso 2","duration_days":15,"temperature_min":"3","temperature_max":"3","humidity_min":"80","humidity_max":"85","rules":rules::continuous("8")},
        {"name":"Paso 3","duration_days":15,"temperature_min":"3","temperature_max":"3","humidity_min":"75","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Paso 4","duration_days":15,"temperature_min":"3","temperature_max":"3","humidity_min":"72","humidity_max":"77","rules":rules::continuous("8")},
        {"name":"Paso 5","duration_days":30,"temperature_min":"4.5","temperature_max":"4.5","humidity_min":"70","humidity_max":"75","rules":rules::continuous("8")},
        {"name":"Paso 6","duration_days":45,"temperature_min":"7","temperature_max":"7","humidity_min":"70","humidity_max":"75","rules":rules::continuous("8")},
        {"name":"Paso 7","duration_days":30,"temperature_min":"10","temperature_max":"10","humidity_min":"70","humidity_max":"75","rules":rules::continuous("8")},
        {"name":"Paso 8","duration_days":null,"temperature_min":"10","temperature_max":"10","humidity_min":"70","humidity_max":"75","rules":rules::continuous("8")}
    ]))?;
    let definition = plans::Publication {
        command_id: str::uuid(),
        expected_revision: 0,
        title: "Plan inicial".into(),
        reason: "Investigation fixture".into(),
        steps,
    };
    plans::create_for_chamber(initial, actor, &definition).await?;
    let version = plans::create_for_chamber(
        destination,
        actor,
        &plans::Publication {
            command_id: str::uuid(),
            ..definition
        },
    )
    .await?["id"]
        .as_i64()
        .unwrap();
    Ok(Setup {
        actor,
        initial,
        destination,
        version,
    })
}

async fn receive(s: &Setup, code: &str, on: &str, quantity: &str) -> laravel::Result<i64> {
    Ok(lot_intakes::receive(
        s.actor,
        &lot_intakes::Reception {
            command_id: str::uuid(),
            code: code.into(),
            quantity: quantity.into(),
            occurred_on: on.parse()?,
            destination_id: Some(s.destination),
            reason: "Historical intake investigation".into(),
        },
    )
    .await?["lot_id"]
        .as_i64()
        .unwrap())
}

#[laravel::test]
async fn delayed_split_preserves_plan_age_and_exposure_and_identifies_the_incompatible_lot(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-01T10:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let reference = receive(&s, "OLDER", "2026-10-15", "10").await?;
    confirm_destination(&s).await?;
    let (_, token) = app::actions::api_tokens::issue(s.actor, "Reparto", false, true, true, 30).await?;
    let received = app
        .post("/api/lots")
        .token(&token)
        .json(json!({"command_id":str::uuid(),"code":"YOUNGER",
        "quantity":"100","occurred_on":"2026-11-12","reason":"Recepción en 102"}))
        .await;
    received.assert_ok();
    let lot = received.json()["lot_id"].as_i64().unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!(
        "/api/lot-portions/{}/distributions",
        received.json()["portion_id"]
    ))
    .token(&token)
    .json(
        json!({"command_id":str::uuid(),"expected_route_revision":1,"occurred_on":"2026-12-05",
            "allocations":[{"destination_id":s.destination,"quantity":"45"},{"destination_id":other,"quantity":"55"}],
            "reason":"Salida declarada"}),
    )
    .await
    .assert_ok();
    let destination = chamber_control::current(s.destination).await?;
    assert_eq!(destination["state"]["reference_lot_id"], reference);
    assert_eq!(destination["state"]["applied"]["humidity_max"], "77");
    assert_eq!(chamber_control::current(s.initial).await?["state"]["mode"], "empty");
    let mismatch = db::query!("SELECT EXISTS(SELECT 1 FROM incidents i JOIN incident_revisions r ON r.incident_id=i.id
        JOIN incident_lots l ON l.revision_id=r.id WHERE i.chamber_id={s.destination} AND i.category='setpoint_mismatch' AND l.lot_id={lot})")
        .scalar::<bool>().await?;
    assert_eq!(mismatch, Some(true));
    let departure: Timestamp = "2026-12-04T23:00:00Z".parse()?;
    for (room, arrival) in [(s.initial, false), (s.destination, true)] {
        let context = deviation_context::build(room, laravel::now().timestamp()).await?;
        let streams = context
            .streams
            .values()
            .filter(|stream| stream.lot_id == lot)
            .collect::<Vec<_>>();
        assert_eq!(streams.len(), 2);
        for stream in streams {
            if arrival {
                assert_eq!(stream.intervals[0].from, departure);
            } else {
                assert_eq!(stream.intervals.last().unwrap().to, departure);
            }
        }
    }
    deviation_processing::run(100).await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM alerts WHERE lot_id={lot}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn late_three_lots_publish_only_their_actual_current_occupancy(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T00:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let first = receive(&s, "LATE-A", "2026-10-15", "555").await?;
    confirm_destination(&s).await?;
    receive(&s, "LATE-B", "2026-10-22", "776").await?;
    let youngest = receive(&s, "LATE-C", "2026-11-12", "747").await?;
    let before = chamber_control::current(s.initial).await?;
    assert!(before["state"]["reference_lot_id"].is_null());
    assert_eq!(
        db::query!("SELECT count(*) FROM incidents WHERE chamber_id={s.initial}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(lot_intakes::sync_due().await?, 0);
    assert_eq!(chamber_control::current(s.initial).await?["state"]["mode"], "empty");
    let current = chamber_control::current(s.destination).await?;
    assert_eq!(current["state"]["reference_lot_id"], first);
    assert_eq!(
        current["state"]["applied"],
        json!({"temperature_min":"3","temperature_max":"3","humidity_min":"72","humidity_max":"77"})
    );
    assert_eq!(current["state"]["next_stage_on"], "2026-12-14");
    let mismatched = db::query!(
        "SELECT EXISTS(SELECT 1 FROM incidents i JOIN incident_revisions r ON r.incident_id=i.id
        JOIN incident_lots l ON l.revision_id=r.id
        WHERE i.chamber_id={s.destination} AND i.category='setpoint_mismatch' AND l.lot_id={youngest})"
    )
    .scalar::<bool>()
    .await?;
    // Verify the lot-specific limits directly rather than relying on a chamber average...
    for (on, age, position, next) in [
        ("2026-10-15", 57, 4, "2026-12-14"),
        ("2026-10-22", 50, 4, "2026-12-21"),
        ("2026-11-12", 29, 2, "2026-12-12"),
    ] {
        let stage = plan_stages::resolve(s.version, on.parse()?, "2026-12-10".parse()?).await?;
        assert_eq!(stage.age_day, age);
        assert_eq!(stage.definition["position"], position);
        assert_eq!(stage.next_stage_on.unwrap().to_string(), next);
    }
    assert_eq!(mismatched, Some(true));
    let history_days =
        db::query!("SELECT DISTINCT effective_on::text FROM chamber_setpoint_history ORDER BY effective_on::text")
            .select_as::<String>()
            .await?;
    assert_eq!(history_days, vec!["2026-12-10"]);
    Ok(())
}

#[laravel::test]
async fn late_initial_reception_preserves_the_fixed_setting_for_the_real_current_102_lot(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T00:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let current_lot = receive(&s, "CURRENT-102", "2026-12-09", "10").await?;
    let state = chamber_control::current(s.initial).await?;
    assert_eq!(state["state"]["mode"], "fixed");
    let attempt = manual_setpoints::apply(
        s.initial,
        s.actor,
        &manual_setpoints::Apply {
            starts_on: None,
            ends_on: None,
            command_id: str::uuid(),
            expected_revision: state["revision"].as_i64().unwrap(),
            reason: "Current lot manual".into(),
            limits: manual_setpoints::Limits {
                temperature_min: "2".into(),
                temperature_max: "2".into(),
                humidity_min: "85".into(),
                humidity_max: "90".into(),
            },
        },
    )
    .await;
    assert!(attempt.is_err());
    receive(&s, "LATE-OLD", "2026-10-15", "555").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let final_state = chamber_control::load(s.initial).await?;
    assert_eq!(final_state.reference_lot_id, Some(current_lot));
    assert!(final_state.active_manual_id.is_none());
    assert_eq!(final_state.snapshot.unwrap(), state["state"]);
    app.assert_database_count("manual_setpoints", 0).await;
    Ok(())
}

#[laravel::test]
async fn late_detection_respects_effective_plans_without_inventing_exposure(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-01T10:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let lot = receive(&s, "LATE-WITH-OLDER-PLAN", "2026-11-12", "747").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let initial = deviation_context::build(s.initial, laravel::now().timestamp()).await?;
    assert!(initial.streams.is_empty());
    assert!(!initial.unassigned.is_empty());
    let context = deviation_context::build(s.destination, laravel::now().timestamp()).await?;
    assert!(!context.unassigned.is_empty());
    assert!(context.unassigned.iter().all(|v| v["reason"] == "no_plan"));
    let starts: Timestamp = "2026-12-01T10:00:00Z".parse()?;
    assert_eq!(context.streams.len(), 2);
    for stream in context.streams.values() {
        assert_eq!(stream.intervals[0].from, starts);
        assert!(
            stream
                .intervals
                .iter()
                .all(|i| i.state == app::actions::conditions::State::Unknown)
        );
    }
    deviation_processing::run(100).await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM alerts WHERE lot_id={lot}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn ordinary_movement_accepts_a_chronological_historical_followup_after_late_intake(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2026-12-10T00:00:00Z").await?;
    app.travel_to("2026-12-10T10:00:00Z".parse::<Timestamp>()?);
    let lot = receive(&s, "LATE-WITH-LATER-HISTORICAL-MOVE", "2026-11-12", "747").await?;
    assert_eq!(lot_intakes::sync_due().await?, 0);
    let portion = db::query!(
        "SELECT p.id FROM lot_portions p WHERE p.lot_id={lot} AND p.chamber_id={s.destination}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let next = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let receipt = production::move_portion(
        portion,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "747".into(),
            destination_id: next,
            occurred_on: "2026-12-01".parse()?,
            next_reference_lot_id: None,
            reason: "Actual later movement entered retrospectively".into(),
        },
    )
    .await?;
    assert_eq!(receipt["lot_id"], lot);
    assert_eq!(lot_intakes::snapshot(lot).await?.unwrap()["due_on"], "2026-11-27");
    Ok(())
}
