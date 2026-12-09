use app::actions::{api_tokens, chamber_plans, plans, production, production_commands};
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
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T11:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Lot corrections') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Lot corrections", false, true, true, 365).await?;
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
            code: "lot-revisions".into(),
            name: "Lot revisions".into(),
            reason: "Test".into(),
        },
    )
    .await?;
    let version = plans::publish(plan.id,actor,&plans::Publication {
        command_id:str::uuid(),expected_revision:0,title:"Stages".into(),reason:"Test".into(),
        steps:serde_json::from_value(json!([
            {"name":"First","duration_days":10,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"},
            {"name":"Final","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80"}
        ]))?,
    }).await?;
    for id in [chamber, other] {
        chamber_plans::publish(
            id,
            actor,
            &chamber_plans::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Assigned".into(),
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
    })
}

async fn receive(_app: &Application, s: &Setup, origin: &str) -> Value {
    production::receive(
        s.actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "ORIGINAL".into(),
            created_on: origin.parse().unwrap(),
            unit: "pieces".into(),
            quantity: "10".into(),
            chamber_id: s.chamber,
            occurred_on: "2026-12-05".parse().unwrap(),
            reason: "Legacy lot fixture".into(),
        },
    )
    .await
    .expect("Receive legacy lot fixture")
}

async fn move_to(app: &Application, s: &Setup, portion: &Value, destination: i64, quantity: &str) -> Value {
    let response = app.post(format!("/api/lot-portions/{portion}/movements")).token(&s.token).json(json!({
        "command_id":str::uuid(),"destination_id":destination,"quantity":quantity,"occurred_on":"2026-12-06","reason":"Transfer"
    })).await;
    response.assert_ok();
    response.json()
}

async fn body(app: &Application, s: &Setup, lot: &Value, origin: &str) -> Value {
    let route = app
        .get(format!("/api/lots/{}/route", lot["lot_id"]))
        .token(&s.token)
        .await;
    route.assert_ok();
    json!({"command_id":str::uuid(),"expected_revision":route.json()["lot_revision"],
        "expected_route_revision":route.json()["route_revision"],"code":"CORRECTED","created_on":origin,"reason":"Correct source record"})
}

async fn current(app: &Application, s: &Setup, chamber: i64) -> Value {
    let response = app
        .get(format!("/api/chambers/{chamber}/setpoint"))
        .token(&s.token)
        .await;
    response.assert_ok();
    response.json()
}

async fn manual(app: &Application, s: &Setup, chamber: i64) -> Value {
    let response = app
        .post(format!("/api/chambers/{chamber}/manual-setpoints"))
        .token(&s.token)
        .json(json!({
            "limits":{"temperature_min":"17","temperature_max":"30","humidity_min":"50","humidity_max":"90"}
        }))
        .await;
    response.assert_ok().assert_json_path("state.mode", "manual");
    response.json()
}

#[laravel::test]
async fn lot_revisions_keep_originals_attribution_fixed_snapshots_and_exact_retries(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    let path = format!("/api/lots/{}/revisions", lot["lot_id"]);
    let input = body(&app, &s, &lot, "2026-11-20").await;
    let response = app.post(&path).token(&s.token).json(input.clone()).await;
    response
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("data.created_on", "2026-11-20");
    let first = response.json();
    let snapshot = app.get(format!("{path}/1")).token(&s.token).await;
    snapshot.assert_ok().assert_json_path("actor_id", s.actor);
    let next = body(&app, &s, &lot, "2026-11-21").await;
    app.post(&path)
        .token(&s.token)
        .json(next)
        .await
        .assert_ok()
        .assert_json_path("previous_id", first["revision_id"].clone());
    let retry = app.post(&path).token(&s.token).json(input.clone()).await;
    retry.assert_ok();
    assert_eq!(retry.json(), first);
    assert_eq!(
        app.get(format!("{path}/1")).token(&s.token).await.json(),
        snapshot.json()
    );
    app.get(format!("{path}/0"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("code", "ORIGINAL")
        .assert_json_path("created_on", "2026-12-01")
        .assert_json_path("receipt", lot.clone());
    app.get(format!("{path}?limit=1&before=2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 1)
        .assert_json_path("next_before", 1);
    app.get(format!("{path}?limit=1&before=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 0)
        .assert_json_path("next_before", Value::Null);
    app.get(format!("{path}/99")).token(&s.token).await.assert_status(404);
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.code", "CORRECTED")
        .assert_json_path("data.revision", 2)
        .assert_json_path("data.created_on", "2026-11-21");
    app.get("/api/lots")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.code", "CORRECTED");
    let trace = app
        .get(format!("/api/lots/{}/trace", lot["lot_id"]))
        .token(&s.token)
        .await;
    trace.assert_ok().assert_json_path("operations.0.kind", "correct_lot");
    let mut conflicting = input;
    conflicting["code"] = json!("OTHER");
    app.post(&path)
        .token(&s.token)
        .json(conflicting)
        .await
        .assert_status(409);
    app.assert_database_count("lot_revisions", 2).await;
    let lot_id = lot["lot_id"].as_i64().unwrap();
    app.assert_database_has("lots", json!({"id":lot_id,"code":"ORIGINAL","created_on":"2026-12-01"}))
        .await;
    let work = db::query!("SELECT count(*) FROM work_requests WHERE lot_revision_id IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(work, Some(2));
    Ok(())
}

#[laravel::test]
async fn lot_corrections_require_permissions_valid_dates_and_fresh_lot_and_route_revisions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    let path = format!("/api/lots/{}/revisions", lot["lot_id"]);
    let input = body(&app, &s, &lot, "2026-11-20").await;
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 365).await?;
    app.post(&path).json(input.clone()).await.assert_status(401);
    app.get(&path).await.assert_status(401);
    app.get(format!("{path}/0")).await.assert_status(401);
    app.get(&path).token(&read).await.assert_ok();
    app.post(&path)
        .token(&read)
        .json(input.clone())
        .await
        .assert_status(403);
    for (field, value) in [
        ("created_on", json!("2026-12-06")),
        ("created_on", json!("0000-01-01")),
        ("created_on", json!("2026-12-09")),
        ("code", json!("")),
        ("reason", json!("")),
        ("actor_id", json!(s.actor)),
        ("unit", json!("kg")),
        ("quantity", json!("20")),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        app.post(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    let mut stale = input.clone();
    stale["expected_revision"] = json!(1);
    app.post(&path).token(&s.token).json(stale).await.assert_status(409);
    move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    app.post(&path).token(&s.token).json(input).await.assert_status(409);
    app.assert_database_count("lot_revisions", 0).await;
    let good = body(&app, &s, &lot, "2026-11-20").await;
    app.post(&path).token(&s.token).json(good).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn correcting_split_lot_age_reselects_both_chambers_and_preserves_applied_history(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, "2026-12-01").await;
    let target = receive(&app, &s, "2026-12-02").await;
    move_to(&app, &s, &old["portion_id"], s.other, "5").await;
    move_to(&app, &s, &target["portion_id"], s.other, "4").await;
    let a = manual(&app, &s, s.chamber).await;
    let b = manual(&app, &s, s.other).await;
    let prior = db::query!("SELECT jsonb_agg(to_jsonb(h) ORDER BY id) FROM chamber_setpoint_history h")
        .scalar::<Value>()
        .await?
        .unwrap();
    let input = body(&app, &s, &target, "2026-11-20").await;
    let response = app
        .post(format!("/api/lots/{}/revisions", target["lot_id"]))
        .token(&s.token)
        .json(input)
        .await;
    response.assert_ok();
    let revision_id = response.json()["revision_id"].clone();
    for chamber in [s.chamber, s.other] {
        let state = current(&app, &s, chamber).await;
        assert_eq!(state["state"]["reference_lot_id"], target["lot_id"]);
        assert_eq!(state["state"]["reference_lot_revision_id"], revision_id);
        assert_eq!(state["state"]["mode"], "automatic");
        assert_eq!(state["state"]["applied"]["temperature_min"], "20");
    }
    for applied in [a, b] {
        let manual_id = applied["state"]["active_manual_id"].as_i64().unwrap();
        app.assert_database_has(
            "manual_setpoint_endings",
            json!({"manual_id":manual_id,"cause":"reference_replaced","effective_on":"2026-12-08"}),
        )
        .await;
    }
    let after = db::query!("SELECT jsonb_agg(to_jsonb(h) ORDER BY id) FROM chamber_setpoint_history h")
        .scalar::<Value>()
        .await?
        .unwrap();
    for original in prior.as_array().unwrap() {
        assert!(after.as_array().unwrap().contains(original));
    }
    let target_id = target["lot_id"].as_i64().unwrap();
    let total = db::query!(
        "SELECT sum(quantity)::text FROM effective_portion_stays WHERE lot_id = {target_id} AND ends_on IS NULL"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(total.as_deref(), Some("10"));
    Ok(())
}

#[laravel::test]
async fn a_same_stage_age_correction_reschedules_manual_expiry_without_rewriting_its_original_deadline(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    let applied = manual(&app, &s, s.chamber).await;
    assert_eq!(applied["state"]["next_stage_on"], "2026-12-11");
    let input = body(&app, &s, &lot, "2026-12-03").await;
    app.post(format!("/api/lots/{}/revisions", lot["lot_id"]))
        .token(&s.token)
        .json(input)
        .await
        .assert_ok();
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["mode"], "manual");
    assert_eq!(state["state"]["next_stage_on"], "2026-12-13");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.next_stage_on", "2026-12-11")
        .assert_json_path("data.0.effective_next_stage_on", "2026-12-13");
    app.travel_to("2026-12-12T12:00:00Z".parse::<Timestamp>()?);
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
    app.travel_to("2026-12-13T00:00:00Z".parse::<Timestamp>()?);
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "automatic");
    let id = applied["state"]["active_manual_id"].as_i64().unwrap();
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({"manual_id":id,"effective_on":"2026-12-13","cause":"stage_changed"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn older_origin_can_shorten_manual_expiry_and_expired_overrides_never_revive(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    let applied = manual(&app, &s, s.chamber).await;
    let input = body(&app, &s, &lot, "2026-11-29").await;
    let path = format!("/api/lots/{}/revisions", lot["lot_id"]);
    let first = app.post(&path).token(&s.token).json(input.clone()).await;
    first.assert_ok();
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["next_stage_on"],
        "2026-12-09"
    );
    app.travel_to("2026-12-10T12:00:00Z".parse::<Timestamp>()?);
    let younger = body(&app, &s, &lot, "2026-12-05").await;
    app.post(&path).token(&s.token).json(younger).await.assert_ok();
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "automatic");
    let id = applied["state"]["active_manual_id"].as_i64().unwrap();
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({"manual_id":id,"effective_on":"2026-12-09"}),
    )
    .await;
    assert_eq!(app.post(&path).token(&s.token).json(input).await.json(), first.json());
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "automatic");
    Ok(())
}

#[laravel::test]
async fn changing_the_reference_lots_stage_ends_its_manual_today_and_keeps_final_stage_semantics(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-11-20").await;
    let applied = manual(&app, &s, s.chamber).await;
    assert_eq!(applied["state"]["next_stage_on"], Value::Null);
    let path = format!("/api/lots/{}/revisions", lot["lot_id"]);
    let still_final = body(&app, &s, &lot, "2026-11-21").await;
    app.post(&path).token(&s.token).json(still_final).await.assert_ok();
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
    let first_stage = body(&app, &s, &lot, "2026-12-01").await;
    app.post(&path).token(&s.token).json(first_stage).await.assert_ok();
    let state = current(&app, &s, s.chamber).await;
    assert_eq!(state["state"]["mode"], "automatic");
    assert_eq!(state["state"]["applied"]["temperature_min"], "4");
    let id = applied["state"]["active_manual_id"].as_i64().unwrap();
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({"manual_id":id,"effective_on":"2026-12-08","cause":"stage_changed"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn an_ambiguous_reference_after_origin_correction_rolls_back_until_explicitly_selected(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let target = receive(&app, &s, "2026-11-20").await;
    let next = receive(&app, &s, "2026-12-01").await;
    receive(&app, &s, "2026-12-01").await;
    let applied = manual(&app, &s, s.chamber).await;
    let mut input = body(&app, &s, &target, "2026-12-02").await;
    let path = format!("/api/lots/{}/revisions", target["lot_id"]);
    let generation = db::query!("SELECT generation FROM deviation_generation WHERE id = 1")
        .scalar::<i64>()
        .await?;
    app.post(&path)
        .token(&s.token)
        .json(input.clone())
        .await
        .assert_status(422);
    app.assert_database_count("lot_revisions", 0).await;
    app.assert_database_count("manual_setpoint_endings", 0).await;
    assert_eq!(
        db::query!("SELECT generation FROM deviation_generation WHERE id = 1")
            .scalar::<i64>()
            .await?,
        generation
    );
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["active_manual_id"],
        applied["state"]["active_manual_id"]
    );
    input["reference_choices"] = json!([{"chamber_id":s.chamber,"lot_id":next["lot_id"]}]);
    app.post(&path).token(&s.token).json(input).await.assert_ok();
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["reference_lot_id"],
        next["lot_id"]
    );
    Ok(())
}

#[laravel::test]
async fn completed_lots_keep_correctable_profiles_and_revision_evidence_is_immutable(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    move_to(&app, &s, &lot["portion_id"], s.terminal, "10").await;
    let input = body(&app, &s, &lot, "2026-11-20").await;
    let path = format!("/api/lots/{}/revisions", lot["lot_id"]);
    let response = app.post(&path).token(&s.token).json(input).await;
    response.assert_ok();
    app.get(format!("/api/lots/{}", lot["lot_id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", true)
        .assert_json_path("data.created_on", "2026-11-20");
    let id = response.json()["revision_id"].as_i64().unwrap();
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE lot_revisions SET code = 'Rewritten' WHERE id = {id}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    let lot_id = lot["lot_id"].as_i64().unwrap();
    let incomplete: laravel::Result<()> = db::transaction(async |_| {
        let on = "2026-12-08".parse()?;
        let command =
            production_commands::begin(str::uuid(), s.actor, "correct_lot", on, "Invalid origin", &json!({})).await?;
        db::query!(
            "INSERT INTO lot_revisions(lot_id,revision,previous_id,command_id,code,created_on)
            VALUES ({lot_id},2,{id},{command},'Invalid','2026-12-07')"
        )
        .insert()
        .await?;
        production_commands::seal(command, json!({})).await?;
        Ok(())
    })
    .await;
    let error = incomplete.expect_err("Origin cannot follow reception");
    assert!(
        error.to_string().contains("Lot corrections preserve reception"),
        "Unexpected error: {error}"
    );
    app.assert_database_count("lot_revisions", 1).await;
    Ok(())
}

#[laravel::test]
async fn partial_lot_edits_preserve_omitted_fields_and_replay_the_original_payload_after_later_edits(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    let applied = manual(&app, &s, s.chamber).await;
    let path = format!("/api/lots/{}", lot["lot_id"]);
    let mut rename = body(&app, &s, &lot, "2026-12-01").await;
    rename.as_object_mut().unwrap().remove("created_on");
    let first = app.patch(&path).token(&s.token).json(rename.clone()).await;
    first.assert_ok().assert_json_path("data.created_on", "2026-12-01");
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");

    let mut origin = body(&app, &s, &lot, "2026-11-20").await;
    origin.as_object_mut().unwrap().remove("code");
    app.patch(&path)
        .token(&s.token)
        .json(origin)
        .await
        .assert_ok()
        .assert_json_path("data.code", "CORRECTED")
        .assert_json_path("data.revision", 2);
    app.patch(&path)
        .token(&s.token)
        .json(rename.clone())
        .await
        .assert_ok()
        .assert_exact_json(first.json());
    let latest = app.get(&path).token(&s.token).await;
    latest.assert_ok().assert_json_path("data.created_on", "2026-11-20");
    assert_eq!(latest.json()["route_revision"], json!(4));
    for chamber in [s.chamber, s.other] {
        let state = current(&app, &s, chamber).await;
        assert_eq!(state["state"]["mode"], "automatic");
        assert_eq!(state["state"]["applied"]["temperature_min"], "20");
    }
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({
            "manual_id":applied["state"]["active_manual_id"],"cause":"stage_changed"
        }),
    )
    .await;
    rename["created_on"] = json!("2026-12-01");
    app.patch(&path).token(&s.token).json(rename).await.assert_status(409);
    app.assert_database_count("lot_revisions", 2).await;
    app.assert_database_count("lot_portions", 3).await;
    app.get(format!("{path}/revisions/0"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("code", "ORIGINAL")
        .assert_json_path("created_on", "2026-12-01");
    Ok(())
}

#[laravel::test]
async fn partial_lot_edits_enforce_permissions_presence_and_both_revision_tokens(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, "2026-12-01").await;
    let path = format!("/api/lots/{}", lot["lot_id"]);
    let mut input = body(&app, &s, &lot, "2026-12-01").await;
    input.as_object_mut().unwrap().remove("created_on");
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 365).await?;
    app.patch(&path).json(input.clone()).await.assert_status(401);
    app.patch(&path)
        .token(&read)
        .json(input.clone())
        .await
        .assert_status(403);
    for (field, value) in [
        ("code", Value::Null),
        ("created_on", Value::Null),
        ("created_on", json!("2026-12-06")),
        ("quantity", json!("20")),
        ("actor_id", json!(s.actor)),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        app.patch(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    let mut empty = input.clone();
    empty.as_object_mut().unwrap().remove("code");
    app.patch(&path).token(&s.token).json(empty).await.assert_status(422);
    let mut stale_lot = input.clone();
    stale_lot["expected_revision"] = json!(1);
    app.patch(&path)
        .token(&s.token)
        .json(stale_lot)
        .await
        .assert_status(409);
    move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    app.patch(&path).token(&s.token).json(input).await.assert_status(409);
    app.assert_database_count("lot_revisions", 0).await;
    Ok(())
}
