#[path = "../database/migrations/2026_12_27_100000_setpoint_effective_time.rs"]
mod effective_time;
#[path = "support/schedule.rs"]
mod schedule;
#[path = "support/stock.rs"]
mod stock;
use app::actions::{api_tokens, chamber_control, plans};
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

fn stages(final_min: &str) -> Vec<plans::Step> {
    let rules = json!([
        {"metric":"temperature", "mode":"continuous", "permitted_below":"0", "permitted_above":"1", "response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"2", "window_hours":null},
        {"metric":"humidity", "mode":"cumulative", "permitted_below":"2", "permitted_above":"2", "response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"2", "window_hours":"8"}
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
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-406'")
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
    for id in [chamber, other] {
        schedule::set(id, actor, Some(version)).await?;
    }
    Ok(Setup {
        actor,
        token,
        chamber,
        other,
        terminal,
    })
}

fn reception(destination: i64, on: &str, quantity: &str) -> Value {
    json!({"command_id":str::uuid(), "code":format!("LOT-{on}"), "quantity":quantity,
        "destination_id":destination, "occurred_on":on, "reason":"Receive lot"})
}

async fn receive(_app: &Application, s: &Setup, chamber: i64, origin: &str, quantity: &str) -> Value {
    stock::place(
        s.actor,
        chamber,
        &format!("LOT-{origin}"),
        quantity,
        origin.parse().unwrap(),
        "2026-12-08".parse().unwrap(),
    )
    .await
    .expect("Receive existing lot fixture")
}

#[laravel::test]
async fn salting_replaces_legacy_limits_and_closes_a_previous_manual_once(app: Application) -> laravel::Result<()> {
    use app::actions::{deviation_context, lot_intakes, production_commands};
    let s = setup(&app).await?;
    let room = lot_intakes::initial_chamber().await?;
    let version = db::query!("SELECT id FROM plan_versions WHERE published_at IS NOT NULL")
        .scalar::<i64>()
        .await?
        .unwrap();
    let revision = schedule::set(room, s.actor, Some(version)).await?;
    let received = receive(&app, &s, room, "2026-12-01", "10").await;
    let lot = received["lot_id"].as_i64().unwrap();
    let step = received["setpoint"]["state"]["step_id"].as_i64().unwrap();
    let now = laravel::now().timestamp();
    let day = production_commands::today()?;
    let limits = json!({"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"});
    let command =
        production_commands::begin(str::uuid(), s.actor, "manual", day, "Ajuste anterior", &json!({})).await?;
    let id=db::query!("INSERT INTO manual_setpoints(chamber_id,reference_lot_id,plan_revision_id,plan_version_id,step_id,starts_on,starts_at,nominal,limits,command_id)
        VALUES({room},{lot},{revision},{version},{step},{day},{now},{limits},{limits},{command}) RETURNING id").insert_returning_id().await?.unwrap();
    production_commands::seal(command, json!({"manual_id":id})).await?;
    db::query!("UPDATE chamber_controls SET active_manual_id={id}, snapshot=snapshot || jsonb_build_object('active_manual_id',{id}::bigint,'mode','manual','applied',{limits}::jsonb) WHERE chamber_id={room}").update().await?;
    app.travel(16.days());
    let live = chamber_control::current(room).await?;
    assert_eq!(live["state"]["mode"], "fixed");
    assert_eq!(live["outside_plan"], false);
    assert_eq!(chamber_control::current(room).await?, live);
    assert!(chamber_control::load(room).await?.active_manual_id.is_none());
    app.assert_database_count("manual_setpoint_endings", 1).await;
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({"manual_id":id,"cause":"plan_changed","command_id":null}),
    )
    .await;
    let context = deviation_context::build(room, laravel::now().timestamp()).await?;
    assert_eq!(context.streams.len(), 2);
    for stream in context.streams.values() {
        let expected = if stream.metric == "temperature" {
            ("1", "4")
        } else {
            ("78", "102")
        };
        assert_eq!((stream.rule.minimum.as_str(), stream.rule.maximum.as_str()), expected);
    }
    Ok(())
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

async fn confirm(app: &Application, s: &Setup, on: &str) -> Value {
    let path = format!("/api/chambers/{}/setpoint-confirmations", s.chamber);
    let target = app
        .get(format!("{path}/create?applied_on={on}"))
        .token(&s.token)
        .await
        .assert_ok()
        .json();
    app.post(&path).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":target["revision"],"step_id":target["step_id"],"applied_on":on})).await.assert_ok().json()
}

#[laravel::test]
async fn upgrading_keeps_legacy_limits_without_inventing_a_confirmation(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    db::query!(
        "UPDATE chamber_controls SET snapshot=(snapshot-'applied_at'-'pending_since') ||
        jsonb_build_object('mode','automatic','applied',snapshot->'nominal') WHERE chamber_id={s.chamber}"
    )
    .update()
    .await?;
    let previous = current(&app, &s, s.chamber).await;
    assert_eq!(previous["state"]["mode"], "pending");
    assert_eq!(previous["state"]["applied"], previous["state"]["nominal"]);
    assert!(previous["state"]["applied_at"].is_null());
    assert_eq!(previous, current(&app, &s, s.chamber).await);
    let manual = apply(&app, &s).await;
    db::query!("UPDATE chamber_controls SET snapshot=snapshot-'applied_at' WHERE chamber_id={s.chamber}")
        .update()
        .await?;
    app.travel(1.day());
    let restored = current(&app, &s, s.chamber).await;
    assert_eq!(restored["state"], manual["state"]);
    assert_eq!(restored, current(&app, &s, s.chamber).await);
    app.travel(6.days());
    let pending = current(&app, &s, s.chamber).await;
    assert_eq!(pending["state"]["applied"], manual["state"]["applied"]);
    assert_eq!(pending["state"]["applied_at"], manual["effective_at"]);
    assert_eq!(pending["state"]["pending_since"], "2026-12-10T23:00:00Z");
    Ok(())
}

#[laravel::test]
async fn the_last_physical_setting_survives_midnight_until_a_dated_confirmation(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let initial = receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    assert_eq!(initial["setpoint"]["state"]["mode"], "pending");
    assert!(initial["setpoint"]["state"]["applied"].is_null());
    let first = confirm(&app, &s, "2026-12-08").await;
    assert_eq!(first["state"]["mode"], "confirmed");
    app.travel(7.days());
    let pending = current(&app, &s, s.chamber).await;
    assert_eq!(pending["state"]["applied"], first["state"]["applied"]);
    assert_eq!(pending["state"]["nominal"]["temperature_min"], "12");
    assert_eq!(pending["state"]["pending_since"], "2026-12-10T23:00:00Z");
    assert_eq!(pending, current(&app, &s, s.chamber).await);
    let saved = confirm(&app, &s, "2026-12-12").await;
    assert_eq!(saved["state"]["mode"], "confirmed");
    assert_eq!(saved["state"]["applied"], pending["state"]["nominal"]);
    assert_eq!(saved["effective_at"], "2026-12-11T23:00:00Z");
    assert_eq!(saved["state"], current(&app, &s, s.chamber).await["state"]);
    let history = app
        .get(format!("/api/chambers/{}/setpoint-history", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .json();
    assert_eq!(history["data"][0]["cause"], "setpoint_confirmed");
    assert_eq!(history["data"][1]["snapshot"]["mode"], "pending");
    assert_eq!(history["data"][0]["effective_on"], "2026-12-12");
    assert!(
        history["data"][0]["recorded_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-15")
    );
    Ok(())
}

#[laravel::test]
async fn historical_confirmation_uses_that_days_step_and_preserves_later_decisions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    apply(&app, &s).await;
    app.travel(6.days());
    let late = confirm(&app, &s, "2026-12-09").await;
    assert_eq!(late["state"]["applied"]["temperature_min"], "4");
    assert_eq!(late["state"]["mode"], "pending");
    assert!(late["state"]["active_manual_id"].is_null());
    let later = confirm(&app, &s, "2026-12-13").await;
    assert_eq!(later["state"]["applied"]["temperature_min"], "12");
    let mut body = manual(later["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-12-10");
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state", later["state"].clone());
    let last = apply(&app, &s).await;
    assert_eq!(confirm(&app, &s, "2026-12-12").await["state"], last["state"]);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn confirmations_require_authority_current_revision_valid_date_and_reviewed_step(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let path = format!("/api/chambers/{}/setpoint-confirmations", s.chamber);
    let (_, read) = api_tokens::issue(s.actor, "Read", false, true, false, 30).await?;
    app.get(format!("{path}/create?applied_on=2026-12-08"))
        .token(&read)
        .await
        .assert_invalid(&["applied_on"]);
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    let state = current(&app, &s, s.chamber).await;
    let mut body = json!({"command_id":str::uuid(),"applied_on":"2026-12-09","step_id":state["state"]["step_id"],"expected_revision":state["revision"]});
    app.post(&path).json(body.clone()).await.assert_status(401);
    app.post(&path).token(&read).json(body.clone()).await.assert_status(403);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_invalid(&["applied_on"]);
    body["applied_on"] = json!("2026-12-08");
    body["step_id"] = json!(999999);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["step_id"] = state["state"]["step_id"].clone();
    let saved = app
        .post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .json();
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_exact_json(saved);
    body["command_id"] = json!(str::uuid());
    app.post(&path).token(&s.token).json(body).await.assert_status(409);
    Ok(())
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

#[laravel::test]
async fn late_manual_has_the_same_calendar_limits_and_incident_as_an_on_time_manual(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    stock::place(
        s.actor,
        s.other,
        "SECOND",
        "10",
        "2026-12-01".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    app.travel_to("2026-12-08T23:00:00Z".parse::<Timestamp>()?);
    apply(&app, &s).await;
    app.travel(2.days().hours(5));
    current(&app, &s, s.chamber).await;
    app.travel(5.days());
    let before = current(&app, &s, s.other).await;
    let mut body = manual(before["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-12-09");
    let path = format!("/api/chambers/{}/manual-setpoints", s.other);
    let saved = app.post(&path).token(&s.token).json(body.clone()).await;
    saved.assert_ok().assert_json_path("state.mode", "manual");
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(saved.json());
    body["starts_on"] = json!("2026-12-10");
    app.post(&path).token(&s.token).json(body).await.assert_status(409);
    let mut summaries = vec![];
    for chamber in [s.chamber, s.other] {
        let summary=db::query!("SELECT jsonb_build_object('start',m.starts_at,'end',e.effective_at,'cause',e.cause,'step',m.step_id,
            'nominal',m.nominal,'applied',m.limits,'status',r.fact_status,'management',r.status,'occurred',r.occurred_on,
            'ended',r.ended_on,'expected',f.expected_limits,'actual',f.applied_limits,'quantity',l.quantity,
            'restored',(SELECT effective_at FROM effective_setpoint_history WHERE id=r.setpoint_history_id))
            FROM manual_setpoints m LEFT JOIN effective_manual_endings e ON e.manual_id=m.id JOIN incidents i ON i.manual_id=m.id
            JOIN LATERAL (SELECT * FROM incident_revisions WHERE incident_id=i.id ORDER BY revision DESC LIMIT 1) r ON true
            JOIN incident_findings f ON f.revision_id=r.id JOIN chamber_setpoint_lots l ON l.history_id=f.setpoint_history_id AND l.lot_id=f.lot_id
            WHERE m.chamber_id={chamber}").scalar::<Value>().await?.unwrap();
        assert_eq!(summary["occurred"], "2026-12-09");
        assert!(summary["ended"].is_null());
        assert_eq!(summary["status"], "active");
        assert!(summary["cause"].is_null());
        assert!(summary["end"].is_null());
        summaries.push(summary);
    }
    assert_eq!(summaries[0], summaries[1]);
    let late = app.get(&path).token(&s.token).await.json();
    assert!(
        late["data"][0]["recorded_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-16")
    );
    Ok(())
}

#[laravel::test]
async fn late_manual_follows_split_portions_and_ends_when_the_chamber_empties(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let mut portion = lot["portion_id"].clone();
    for (date, quantity) in [("2026-12-10", "4"), ("2026-12-12", "6")] {
        app.travel(2.days());
        let mut body = movement(s.terminal, quantity);
        body["occurred_on"] = json!(date);
        let moved = app
            .post(format!("/api/lot-portions/{portion}/movements"))
            .token(&s.token)
            .json(body)
            .await;
        moved.assert_ok();
        portion = moved.json()["remainder_portion_id"].clone();
    }
    app.travel(3.days());
    let empty = current(&app, &s, s.chamber).await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let mut body = manual(empty["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-12-09");
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state.mode", "empty");
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "empty")
        .assert_json_path("data.0.ending.effective_on", "2026-12-12");
    let quantities = db::query!(
        "SELECT l.quantity::text FROM effective_setpoint_history h JOIN chamber_setpoint_lots l ON l.history_id=h.id
        WHERE h.chamber_id={s.chamber} AND h.snapshot->>'mode'='manual' ORDER BY h.effective_at"
    )
    .select_as::<String>()
    .await?;
    assert_eq!(quantities, ["10", "6"]);
    let findings = db::query!(
        "SELECT p.quantity::text FROM incident_findings f JOIN incident_revisions r ON r.id=f.revision_id
        JOIN lot_portions p ON p.id=f.portion_id WHERE r.fact_status='active' ORDER BY r.revision"
    )
    .select_as::<String>()
    .await?;
    assert_eq!(findings, quantities);
    Ok(())
}

#[laravel::test]
async fn a_late_withdrawal_shortens_an_ended_manual_without_moving_the_later_one_or_its_case(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = apply(&app, &s).await;
    let id = app.get("/api/incidents").token(&s.token).await.json()["data"][0]["id"]
        .as_i64()
        .unwrap();
    app.patch(format!("/api/incidents/{id}/management"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"status":"closed"}))
        .await
        .assert_ok();
    app.travel(4.days());
    let second = apply(&app, &s).await;
    app.travel(2.days());
    let body = json!({"command_id":str::uuid(),"expected_revision":second["revision"],"manual_id":first["state"]["active_manual_id"],"ends_on":"2026-12-10","reason":"Return to plan"});
    let path = format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber);
    let saved = app.post(&path).token(&s.token).json(body.clone()).await;
    saved.assert_ok().assert_json_path("state", second["state"].clone());
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_exact_json(saved.json());
    app.get(format!("/api/incidents/{id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.status", "closed")
        .assert_json_path("data.new_evidence_since_closure", true)
        .assert_json_path("data.ended_on", "2026-12-10");
    app.assert_database_count("incidents", 3).await;
    app.assert_database_has(
        "incidents",
        json!({"category":"setpoint_mismatch","chamber_id":s.chamber}),
    )
    .await;
    app.assert_database_count("manual_setpoint_endings", 2).await;
    let list = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    app.get(&list)
        .token(&s.token)
        .await
        .assert_json_path("data.1.ending.cause", "withdrawn")
        .assert_json_path("data.1.ending.effective_on", "2026-12-10");
    let mut backfill = manual(saved.json()["revision"].as_i64().unwrap(), "18");
    backfill["starts_on"] = json!("2026-12-11");
    app.post(&list)
        .token(&s.token)
        .json(backfill)
        .await
        .assert_ok()
        .assert_json_path("state", second["state"].clone());
    let active = second["state"]["active_manual_id"].as_i64().unwrap();
    app.get(format!("{list}?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", active)
        .assert_json_path("next_before", active);
    app.get(format!("{list}?limit=1&before={active}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.starts_on", "2026-12-11")
        .assert_json_path("data.0.ending.cause", "replaced")
        .assert_json_path("data.0.ending.effective_on", "2026-12-12");
    assert_eq!(current(&app, &s, s.chamber).await["state"], second["state"]);
    app.get(format!("{list}?manual_id={active}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", active);
    let history = format!("/api/chambers/{}/setpoint-history?limit=1", s.chamber);
    let first_page = app.get(&history).token(&s.token).await.assert_ok().json();
    assert_eq!(first_page["data"][0]["snapshot"], second["state"]);
    app.get(format!("{history}&before={}", first_page["next_before"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.effective_on", "2026-12-11");
    let trace = format!("/api/lots/{}/trace?limit=1&before_command=0", lot["lot_id"]);
    let page = app
        .get(&trace)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("operations", 0)
        .assert_json_path("setpoints.0.effective_on", "2026-12-12")
        .json();
    app.get(format!("{trace}&before_setpoint={}", page["next_before_setpoint"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("setpoints.0.effective_on", "2026-12-11");
    Ok(())
}

#[laravel::test]
async fn backdated_replacement_and_withdrawal_update_live_control_without_reviving_the_first_manual(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let first = apply(&app, &s).await;
    app.travel(7.days());
    let path = format!("/api/chambers/{}", s.chamber);
    let mut body = manual(first["revision"].as_i64().unwrap(), "19");
    body["starts_on"] = json!("2026-12-10");
    let saved = app
        .post(format!("{path}/manual-setpoints"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state.applied.temperature_min", "19")
        .assert_json_path("ended_at", Value::Null)
        .json();
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["active_manual_id"],
        saved["manual_id"]
    );
    let withdraw = format!("{path}/manual-setpoint-withdrawals");
    let mut removal = json!({"manual_id":saved["manual_id"],"ends_on":"2026-12-13","expected_revision":first["revision"],"command_id":str::uuid(),"reason":"Fin de ajuste"});
    app.post(&withdraw)
        .token(&s.token)
        .json(removal.clone())
        .await
        .assert_status(409);
    removal["expected_revision"] = saved["revision"].clone();
    let receipt = app
        .post(&withdraw)
        .token(&s.token)
        .json(removal)
        .await
        .assert_ok()
        .assert_json_path("state.mode", "pending")
        .assert_json_path("state.active_manual_id", Value::Null)
        .assert_json_path("state.pending_since", "2026-12-12T23:00:00Z")
        .assert_json_path("state.applied_at", saved["effective_at"].clone())
        .assert_json_path("state.applied.temperature_min", "19")
        .assert_json_path("state.nominal.temperature_min", "12")
        .json();
    let live = current(&app, &s, s.chamber).await;
    assert_eq!(live["revision"], receipt["revision"]);
    app.get(format!("{path}/setpoint-history"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.effective_on", "2026-12-13")
        .assert_json_path("data.0.snapshot", live["state"].clone())
        .assert_json_path("data.1.effective_on", "2026-12-10")
        .assert_json_path("data.1.snapshot", saved["state"].clone());
    app.get(format!("{path}/manual-setpoints"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.cause", "withdrawn")
        .assert_json_path("data.1.ending.cause", "replaced")
        .assert_json_path("data.1.ending.effective_on", "2026-12-10");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn historical_confirmation_does_not_revive_a_manual_after_a_gap(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = app
        .post("/api/lots")
        .token(&s.token)
        .json(reception(s.chamber, "2026-11-20", "10"))
        .await
        .assert_ok()
        .json();
    apply(&app, &s).await;
    app.travel(7.days());
    app.patch(format!("/api/lots/{}/history-knowledge",lot["lot_id"])).token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Tramo desconocido","gaps":[{"from":"2026-12-10","to":"2026-12-12"}]})).await.assert_ok();
    let saved = confirm(&app, &s, "2026-12-09").await;
    assert_eq!(saved["state"]["mode"], "pending");
    assert_eq!(saved["state"]["pending_since"], "2026-12-11T23:00:00Z");
    assert!(saved["state"]["active_manual_id"].is_null());
    assert!(saved["state"]["applied"].is_null());
    assert_eq!(saved["state"], current(&app, &s, s.chamber).await["state"]);
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.effective_on", "2026-12-09");
    Ok(())
}

#[laravel::test]
async fn a_resolved_gap_no_longer_interrupts_a_replayed_confirmation(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = app
        .post("/api/lots")
        .token(&s.token)
        .json(reception(s.chamber, "2026-11-20", "10"))
        .await
        .assert_ok()
        .json();
    app.travel(7.days());
    let gap = json!({"from":"2026-12-10","to":"2026-12-11"});
    let path = format!("/api/lots/{}/history-knowledge", lot["lot_id"]);
    app.patch(&path).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Dos lagunas","gaps":[gap,{"from":"2026-12-12","to":"2026-12-13"}]})).await.assert_ok();
    assert_eq!(confirm(&app, &s, "2026-12-09").await["state"]["mode"], "pending");
    app.patch(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Segunda estancia conocida","gaps":[gap]}))
        .await
        .assert_ok();
    let saved = confirm(&app, &s, "2026-12-11").await;
    assert_eq!(saved["state"]["mode"], "confirmed");
    assert_eq!(saved["state"]["applied_at"], "2026-12-10T23:00:00Z");
    Ok(())
}

#[laravel::test]
async fn late_adjustments_on_the_first_day_start_at_the_recorded_intake(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-08", "10").await;
    app.travel(2.days());
    let saved = confirm(&app, &s, "2026-12-08").await;
    assert_eq!(saved["state"]["applied_at"], "2026-12-08T11:00:00Z");
    let mut body = manual(saved["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-12-08");
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state.applied_at", "2026-12-08T11:00:00Z");
    Ok(())
}

#[laravel::test]
async fn backdated_splits_cannot_move_a_remainder_before_its_arrival(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = receive(&app, &s, s.other, "2026-11-20", "10").await;
    app.travel(2.days());
    let mut portion = lot["portion_id"].clone();
    for (destination, quantity, output) in [
        (s.chamber, "10", "moved_portion_id"),
        (s.terminal, "4", "remainder_portion_id"),
        (s.terminal, "2", "remainder_portion_id"),
    ] {
        let mut input = movement(destination, quantity);
        input["occurred_on"] = json!("2026-12-10");
        let saved = app
            .post(format!("/api/lot-portions/{portion}/movements"))
            .token(&s.token)
            .json(input)
            .await
            .assert_ok()
            .json();
        portion = saved[output].clone();
        app.travel(1.day());
    }
    let saved = confirm(&app, &s, "2026-12-10").await;
    assert_eq!(saved["state"]["applied_at"], "2026-12-10T11:00:00Z");
    assert_eq!(saved["state"]["participants"][0]["portion_ids"], json!([portion]));
    Ok(())
}

#[laravel::test]
async fn replay_keeps_the_setting_when_the_new_lot_arrived_before_the_old_one_left(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    app.travel(2.days());
    let day = "2026-12-10".parse()?;
    stock::place(s.actor, s.chamber, "NEXT", "10", day, day).await?;
    app.travel(1.hour());
    let mut input = movement(s.terminal, "10");
    input["occurred_on"] = json!("2026-12-10");
    app.post(format!("/api/lot-portions/{}/movements", old["portion_id"]))
        .token(&s.token)
        .json(input)
        .await
        .assert_ok();
    app.travel(1.day());
    let saved = confirm(&app, &s, "2026-12-09").await;
    assert_eq!(saved["state"]["applied"]["temperature_min"], "12");
    assert_eq!(saved["state"]["nominal"]["temperature_min"], "4");
    assert_eq!(saved["state"]["pending_since"], "2026-12-10T12:00:00Z");
    app.get(format!("/api/chambers/{}/setpoint-history", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.participant_count", 1)
        .assert_json_path("data.1.participant_count", 2)
        .assert_json_path("data.2.snapshot.mode", "confirmed");
    Ok(())
}

#[laravel::test]
async fn replay_keeps_each_arrival_time_in_an_occupied_chamber(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    app.travel(2.days());
    for code in ["SECOND", "THIRD"] {
        let day = "2026-12-10".parse()?;
        stock::place(s.actor, s.chamber, code, "10", day, day).await?;
        app.travel(1.hour());
    }
    app.travel(1.day());
    for on in ["2026-12-09", "2026-12-10"] {
        confirm(&app, &s, on).await;
        app.get(format!("/api/chambers/{}/setpoint-history", s.chamber))
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_path("data.0.effective_at", "2026-12-10T12:00:00+00:00")
            .assert_json_path("data.0.participant_count", 3)
            .assert_json_path("data.1.effective_at", "2026-12-10T11:00:00+00:00")
            .assert_json_path("data.1.participant_count", 2)
            .assert_json_path("data.2.participant_count", 1);
    }
    Ok(())
}

#[laravel::test]
async fn a_recorded_arrival_after_a_gap_keeps_its_effective_instant(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = app
        .post("/api/lots")
        .token(&s.token)
        .json(reception(s.chamber, "2026-11-20", "10"))
        .await
        .assert_ok()
        .json();
    app.travel(4.days());
    let day = "2026-12-12".parse()?;
    stock::place(s.actor, s.chamber, "RESUMED", "10", day, day).await?;
    app.travel(3.days());
    app.patch(format!("/api/lots/{}/history-knowledge",lot["lot_id"])).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Tramo desconocido","gaps":[{"from":"2026-12-10","to":"2026-12-14"}]})).await.assert_ok();
    confirm(&app, &s, "2026-12-09").await;
    app.get(format!("/api/chambers/{}/setpoint-history", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.1.effective_at", "2026-12-12T11:00:00+00:00")
        .assert_json_path("data.2.snapshot.mode", "empty");
    Ok(())
}

#[laravel::test]
async fn replay_stops_at_a_quantity_correction_that_emptied_the_room_before_a_new_intake(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let lot = app
        .post("/api/lots")
        .token(&s.token)
        .json(reception(s.chamber, "2026-11-20", "10"))
        .await
        .assert_ok()
        .json();
    app.travel(2.days());
    let mut input = movement(s.other, "5");
    input["occurred_on"] = json!("2026-12-10");
    app.post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(input)
        .await
        .assert_ok();
    let id = lot["lot_id"].as_i64().unwrap();
    let path = format!("/api/lots/{id}/quantity");
    let route = app::actions::movement_replay::route_revision(id).await?;
    let mut body = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route,"initial_quantity":"5","reason":"Recuento"});
    let preview = app
        .patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .json();
    body["reviewed_changes"] = preview["changes"].clone();
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "empty");
    app.travel(1.hour());
    let day = "2026-12-10".parse()?;
    stock::place(s.actor, s.chamber, "NEW", "10", day, day).await?;
    let before = current(&app, &s, s.chamber).await;
    let saved = confirm(&app, &s, "2026-12-09").await;
    assert_eq!(saved["state"], before["state"]);
    assert!(saved["state"]["applied"].is_null());
    Ok(())
}

#[laravel::test]
async fn correcting_a_withdrawal_does_not_confirm_the_next_stage(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    let manual = apply(&app, &s).await;
    app.travel(7.days());
    let path = format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber);
    for (date, since) in [
        ("2026-12-13", "2026-12-12T23:00:00Z"),
        ("2026-12-10", "2026-12-10T23:00:00Z"),
    ] {
        let revision = current(&app, &s, s.chamber).await["revision"].clone();
        app.post(&path).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":revision,"reason":"Fin de ajuste","manual_id":manual["manual_id"],"ends_on":date})).await.assert_ok()
            .assert_json_path("state.applied.temperature_min","17").assert_json_path("state.mode","pending")
            .assert_json_path("state.pending_since",since);
    }
    assert_eq!(
        current(&app, &s, s.chamber).await["state"]["pending_since"],
        "2026-12-10T23:00:00Z"
    );
    Ok(())
}

#[laravel::test]
async fn withdrawing_matching_limits_stays_pending_until_the_operator_applies_the_plan(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let initial = current(&app, &s, s.chamber).await;
    let mut body = manual(initial["revision"].as_i64().unwrap(), "12");
    body["limits"] = initial["state"]["nominal"].clone();
    let applied = app
        .post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .json();
    app.travel(1.hour());
    let path = format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber);
    let withdrawal = json!({"manual_id":applied["manual_id"],"expected_revision":applied["revision"],"command_id":str::uuid(),"reason":"Fin de ajuste"});
    let withdrawn = app
        .post(&path)
        .token(&s.token)
        .json(withdrawal.clone())
        .await
        .assert_ok()
        .json();
    app.travel(1.day());
    let live = current(&app, &s, s.chamber).await;
    assert_eq!(live["state"], withdrawn["state"]);
    assert_eq!(live["state"]["mode"], "pending");
    assert_eq!(live["state"]["pending_since"], withdrawn["effective_at"]);
    assert_eq!(live["state"]["applied_at"], applied["effective_at"]);
    assert_eq!(live["state"]["withdrawn_manual_id"], applied["manual_id"]);
    assert_eq!(
        app.post(&path)
            .token(&s.token)
            .json(withdrawal)
            .await
            .assert_ok()
            .json(),
        withdrawn
    );
    let plan = confirm(&app, &s, "2026-12-09").await;
    assert_eq!(plan["state"]["mode"], "confirmed");
    assert!(plan["state"]["pending_since"].is_null());
    assert!(plan["state"]["withdrawn_manual_id"].is_null());
    assert_eq!(plan["state"]["applied_at"], plan["effective_at"]);
    Ok(())
}

#[laravel::test]
async fn equivalent_decimals_preserve_confirmation_and_pending_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let confirmed = confirm(&app, &s, "2026-12-08").await;
    let mut pending = Value::Null;
    for min in ["12.0", "13", "13.00"] {
        app.travel(1.hour());
        publish_plan(&s, min).await?;
        let live = current(&app, &s, s.chamber).await;
        assert_eq!(live["state"]["applied"], confirmed["state"]["applied"]);
        match min {
            "12.0" => assert_eq!(live["state"]["mode"], "confirmed"),
            "13" => {
                pending = live["state"]["pending_since"].clone();
                assert!(pending.is_string());
            }
            _ => assert_eq!(live["state"]["pending_since"], pending),
        }
    }
    Ok(())
}

#[laravel::test]
async fn delayed_stage_and_plan_publication_keep_the_last_manual_limits(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    let original = apply(&app, &s).await;
    app.travel(5.days());
    publish_plan(&s, "15").await?;
    app.get(format!("/api/chambers/{}/setpoint-history", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.effective_on", "2026-12-13")
        .assert_json_path("data.0.snapshot.nominal.temperature_min", "15")
        .assert_json_path("data.0.snapshot.applied.temperature_min", "17")
        .assert_json_path("data.1.effective_on", "2026-12-11")
        .assert_json_path("data.1.snapshot.nominal.temperature_min", "12")
        .assert_json_path("data.1.snapshot.applied.temperature_min", "17")
        .assert_json_path(
            "data.1.snapshot.plan_revision_id",
            original["state"]["plan_revision_id"].clone(),
        );
    Ok(())
}

async fn publish_plan(s: &Setup, min: &str) -> laravel::Result<()> {
    let plan = plans::register(
        s.actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: format!("replacement-{}", str::uuid()),
            name: format!("Replacement {min}"),
            reason: "New stages".into(),
        },
    )
    .await?;
    let version = plans::publish(
        plan.id,
        s.actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 0,
            title: "New".into(),
            reason: "New stages".into(),
            steps: stages(min),
        },
    )
    .await?;
    app::actions::chamber_plans::activate(
        s.chamber,
        version,
        s.actor,
        str::uuid(),
        "New plan",
        laravel::now().timestamp(),
    )
    .await
}

#[laravel::test]
async fn a_stay_without_live_history_can_be_corrected_but_gaps_cannot_be_filled_by_a_manual(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let document = json!({"code":"GAPS","received_on":"2026-10-17","quantity":"12","destination_id":s.chamber,"current_confirmed":true,
        "movements":[{"input":"intake","quantity":"12","destination_id":s.other,"occurred_on":"2026-11-16"}],
        "gaps":[{"from":"2026-11-20","to":"2026-12-01"}]});
    let draft = app
        .post("/api/lot-registrations")
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Registro tardío","document":document}))
        .await
        .assert_ok()
        .json();
    app.post(format!(
        "/api/lot-registrations/{}/publication",
        draft["registration_id"]
    ))
    .token(&s.token)
    .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Publicar"}))
    .await
    .assert_ok();
    let initial = current(&app, &s, s.chamber).await;
    assert_eq!(initial["revision"], 0);
    let mut body = manual(0, "17");
    body["starts_on"] = json!("2026-11-04");
    body["ends_on"] = json!("2026-11-06");
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state", initial["state"].clone());
    app.get(format!("/api/chambers/{}/setpoint-history", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.effective_on", "2026-11-16")
        .assert_json_path("data.0.snapshot.mode", "empty")
        .assert_json_path("data.1.effective_on", "2026-11-06");
    let before = current(&app, &s, s.other).await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.other);
    let mut body = manual(before["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-11-23");
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["starts_on"] = json!("2026-11-17");
    let mut resumed = before["state"].clone();
    resumed["pending_since"] = json!("2026-11-30T23:00:00Z");
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state", resumed);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending.effective_on", "2026-11-20");
    Ok(())
}

#[laravel::test]
async fn a_historical_adjustment_respects_an_operators_tied_reference_and_a_later_withdrawal(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-01", "10").await;
    receive(&app, &s, s.chamber, "2026-11-10", "10").await;
    let chosen = stock::place(
        s.actor,
        s.chamber,
        "TIED",
        "11",
        "2026-11-10".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    let mut move_body = movement(s.terminal, "10");
    move_body["next_reference_lot_id"] = chosen["lot_id"].clone();
    app.post(format!("/api/lot-portions/{}/movements", old["portion_id"]))
        .token(&s.token)
        .json(move_body)
        .await
        .assert_ok();
    let first = apply(&app, &s).await;
    app.travel(4.days());
    let saved=app.post(format!("/api/chambers/{}/manual-setpoint-withdrawals",s.chamber)).token(&s.token).json(json!({"manual_id":first["state"]["active_manual_id"],"expected_revision":first["revision"],"command_id":str::uuid(),"reason":"Fin"})).await.assert_ok().json();
    app.travel(2.days());
    let mut body = manual(saved["revision"].as_i64().unwrap(), "19");
    body["starts_on"] = json!("2026-12-09");
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("state.mode", "pending")
        .assert_json_path("state.pending_since", saved["effective_at"].clone())
        .assert_json_path("state.active_manual_id", Value::Null)
        .assert_json_path("state.applied.temperature_min", "19")
        .assert_json_path("state.applied_at", "2026-12-08T23:00:00Z");
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.reference_lot_id", chosen["lot_id"].clone())
        .assert_json_path("data.0.ending.cause", "withdrawn")
        .assert_json_path("data.0.ending.effective_on", "2026-12-12")
        .assert_json_path("data.1.ending.effective_on", "2026-12-09");
    Ok(())
}

#[laravel::test]
async fn backdated_manual_days_follow_madrid_time_across_both_clock_changes(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-01", "10").await;
    app.travel_to("2027-11-02T10:00:00Z".parse::<Timestamp>()?);
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    for (start, end, hours) in [("2027-03-28", "2027-03-29", 23), ("2027-10-31", "2027-11-01", 25)] {
        let current = current(&app, &s, s.chamber).await;
        let mut body = manual(current["revision"].as_i64().unwrap(), "17");
        body["starts_on"] = json!(start);
        body["ends_on"] = json!(end);
        let receipt = app.post(&path).token(&s.token).json(body).await.assert_ok().json();
        let from = receipt["effective_at"].as_str().unwrap().parse::<Timestamp>()?;
        let to = receipt["ended_at"].as_str().unwrap().parse::<Timestamp>()?;
        assert_eq!(to, from.checked_add(hours.hours())?);
    }
    Ok(())
}

#[laravel::test]
async fn impossible_manual_periods_roll_back_and_a_completed_period_never_becomes_live(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    app.travel(6.days());
    let before = current(&app, &s, s.chamber).await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    for (start, end, status) in [
        ("2026-12-15", None, 422),
        ("2026-12-07", None, 409),
        ("2026-12-09", Some("2026-12-08"), 422),
        ("2026-12-09", Some("2026-12-16"), 422),
        ("2026-12-09", Some("2026-12-10"), 200),
    ] {
        let mut body = manual(before["revision"].as_i64().unwrap(), "17");
        body["starts_on"] = json!(start);
        body["ends_on"] = json!(end);
        app.post(&path).token(&s.token).json(body).await.assert_status(status);
    }
    app.assert_database_count("manual_setpoints", 1).await;
    app.get(&path)
        .token(&s.token)
        .await
        .assert_json_path("data.0.ending.cause", "withdrawn")
        .assert_json_path("data.0.ending.effective_on", "2026-12-10");
    let after = current(&app, &s, s.chamber).await;
    assert!(after["state"]["active_manual_id"].is_null());
    assert_eq!(after["state"]["applied"]["temperature_min"], "17");
    assert_eq!(after["state"]["applied_at"], "2026-12-08T23:00:00Z");
    assert_eq!(after["state"]["nominal"], before["state"]["nominal"]);
    assert_eq!(after["state"]["mode"], "pending");
    Ok(())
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
async fn reference_departure_keeps_manual_and_uses_the_oldest_remaining_lot(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let governing = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let oldest_remaining = receive(&app, &s, s.chamber, "2026-12-02", "5").await;
    receive(&app, &s, s.chamber, "2026-12-06", "4").await;
    apply(&app, &s).await;
    let moved = move_to(&app, &s, &governing["portion_id"], s.terminal, "10").await;
    assert_eq!(moved["source"]["state"]["reference_lot_id"], oldest_remaining["lot_id"]);
    assert_eq!(moved["source"]["state"]["mode"], "manual");
    assert_eq!(moved["source"]["state"]["nominal"]["temperature_min"], "4");
    assert_eq!(moved["source"]["state"]["applied"]["temperature_min"], "17");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending", Value::Null);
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
    assert_eq!(partial["destination"]["state"]["mode"], "pending");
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
async fn manual_persists_across_stages_until_explicit_replacement_or_withdrawal(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-01", "10").await;
    apply(&app, &s).await;
    app.travel_to("2026-12-10T23:00:00Z".parse::<Timestamp>()?);
    let pending = current(&app, &s, s.chamber).await;
    assert_eq!(pending["state"]["mode"], "manual");
    assert_eq!(pending["state"]["applied"]["temperature_min"], "17");
    assert_eq!(pending["state"]["nominal"]["temperature_min"], "12");
    assert!(pending["state"]["pending_since"].is_string());
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending", Value::Null);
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
        "manual_id":replaced["state"]["active_manual_id"], "reason":"Fin de ajuste"});
    app.travel(1.hour());
    let response = app
        .post(format!("/api/chambers/{}/manual-setpoint-withdrawals", s.chamber))
        .token(&s.token)
        .json(body.clone())
        .await;
    response
        .assert_ok()
        .assert_json_path("state.mode", "pending")
        .assert_json_path("state.active_manual_id", Value::Null)
        .assert_json_path("state.applied", replaced["state"]["applied"].clone())
        .assert_json_path("state.applied_at", replaced["effective_at"].clone())
        .assert_json_path("state.pending_since", response.json()["effective_at"].clone())
        .assert_json_path("state.nominal.temperature_min", "12");
    let pending = current(&app, &s, s.chamber).await;
    assert_eq!(pending["state"], response.json()["state"]);
    assert_eq!(pending["outside_plan"], true);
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
        .assert_json_path("data.0.chamber_id", app::actions::lot_intakes::initial_chamber().await?);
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
        .assert_status(422);
    app.assert_database_count("lots", 0).await;

    let input = reception(s.other, "2026-12-08", "10");
    let received = app.post("/api/lots").token(&s.token).json(input).await;
    received.assert_ok().assert_json_path("unit", "pieces");
    let lot = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    app.post(format!("/api/lot-portions/{}/movements", lot["portion_id"]))
        .token(&s.token)
        .json(movement(s.other, "2.5"))
        .await
        .assert_invalid(&["quantity"]);
    let moved = move_to(&app, &s, &lot["portion_id"], s.other, "4").await;
    app.patch(format!("/api/movements/{}", moved["operation_id"]))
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
        .assert_json_path("source.state.mode", "manual");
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
async fn migrating_existing_manual_records_keeps_their_history_and_evidence_guards(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    apply(&app, &s).await;
    app.travel(1.day());
    let active = apply(&app, &s).await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let before = app.get(&path).token(&s.token).await.assert_ok().json();
    // Restore the pre-migration columns on this test's isolated database copy.
    db::query!(
        "SET CONSTRAINTS ALL IMMEDIATE;
        DROP VIEW setpoint_stays, effective_setpoint_history, effective_manual_endings;
        DROP TABLE setpoint_supersessions;
        ALTER TABLE chamber_setpoint_history DROP COLUMN effective_at;
        ALTER TABLE manual_setpoints DROP COLUMN starts_at;
        ALTER TABLE manual_setpoint_endings DROP COLUMN effective_at, ADD PRIMARY KEY(manual_id);
        SET CONSTRAINTS ALL DEFERRED"
    )
    .unprepared()
    .await?;
    db::transaction(async |tx| effective_time::migrate(tx).await).await?;
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_exact_json(before);
    assert_eq!(current(&app, &s, s.chamber).await["state"], active["state"]);
    let protected=db::query!("SELECT count(*) FROM pg_trigger WHERE tgname IN ('setpoint_history_immutable','manual_setpoints_immutable','manual_endings_immutable') AND tgenabled='O'").scalar::<i64>().await?;
    assert_eq!(protected, Some(3));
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
async fn an_older_arrival_changes_the_nominal_stage_only(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    apply(&app, &s).await;
    let older = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    assert_eq!(older["setpoint"]["state"]["reference_lot_id"], older["lot_id"]);
    assert_eq!(older["setpoint"]["state"]["mode"], "manual");
    assert_eq!(older["setpoint"]["state"]["applied"]["temperature_min"], "17");
    assert_eq!(older["setpoint"]["state"]["nominal"]["temperature_min"], "12");
    app.get(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.ending", Value::Null);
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
    assert_eq!(moved["destination"]["state"]["nominal"]["temperature_min"], "12");
    assert_eq!(moved["destination"]["state"]["applied"]["temperature_min"], "17");
    assert_eq!(moved["destination"]["state"]["mode"], "manual");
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
        .assert_json_missing_path("data.0.actor_id")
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
    assert_eq!(current(&app, &s, s.chamber).await["state"]["mode"], "manual");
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
    json!({"command_id":str::uuid(),"expected_revision":revision,"expected_route_revision":2,"reason":"Correct the recorded movement",
        "status":if destination.is_some(){"corrected"}else{"cancelled"},"destination_id":destination,
        "quantity":quantity,"occurred_on":"2026-12-08"})
}

#[laravel::test]
async fn saving_manual_limits_creates_one_incident_with_all_affected_lots_atomically(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let young = receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let body = json!({"command_id":str::uuid(),"expected_revision":current(&app,&s,s.chamber).await["revision"],"reason":"Manual change","limits":{"temperature_min":"17","temperature_max":"30","humidity_min":"50","humidity_max":"90"}});
    let saved = app.post(&path).token(&s.token).json(body.clone()).await;
    saved.assert_ok();
    app.post(&path)
        .token(&s.token)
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
            .get(format!("/api/incidents?lot_id={}", lot["lot_id"]))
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
        .json(json!({"command_id":str::uuid(),"expected_revision":incident["revision"],"title":"Rewrite","description":"Rewrite"}))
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
            "command_id":str::uuid(),"expected_revision":current(&app,&s,s.chamber).await["revision"],"reason":"Manual change","limits":{"temperature_min":"13","temperature_max":"20","humidity_min":"70","humidity_max":"80"}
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
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"status":"closed"}))
        .await
        .assert_ok()
        .assert_json_path("data.fact_status", "active");
    app.post(format!("/api/incidents/{id}/actions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Anotado por el operador."}))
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
    app.assert_database_count("incidents", 2).await;
    app.get("/api/incidents?fact_status=active")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.category", "setpoint_mismatch");
    Ok(())
}

#[laravel::test]
async fn repeated_replay_does_not_restore_a_deleted_mismatch_after_a_split(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    confirm(&app, &s, "2026-12-08").await;
    let row = app.get("/api/incidents").token(&s.token).await.assert_ok().json()["data"][0].clone();
    app.delete(format!("/api/incidents/{}", row["id"]))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":row["revision"],"reason":"Duplicada"}))
        .await
        .assert_ok();
    app.travel(7.days());
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    for (from, to) in [("2026-12-09", "2026-12-10"), ("2026-12-12", "2026-12-13")] {
        let state = current(&app, &s, s.chamber).await;
        let mut body = manual(state["revision"].as_i64().unwrap(), "17");
        // Only the younger lot is incompatible, including after the manual override ends.
        body["limits"] = json!({"temperature_min":"17","temperature_max":"18","humidity_min":"70","humidity_max":"75"});
        body["starts_on"] = json!(from);
        body["ends_on"] = json!(to);
        app.post(&path).token(&s.token).json(body).await.assert_ok();
        app.get("/api/incidents?fact_status=active")
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_count_at("data", 0);
    }
    app.get("/api/incidents")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.category", "manual_setpoint")
        .assert_json_path("data.1.category", "manual_setpoint");
    Ok(())
}

#[laravel::test]
async fn retroactive_limits_split_and_merge_mismatches_without_moving_an_operators_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    confirm(&app, &s, "2026-12-08").await;
    let id = app.get("/api/incidents").token(&s.token).await.assert_ok().json()["data"][0]["id"]
        .as_i64()
        .unwrap();
    let original = format!("/api/incidents/{id}");
    app.patch(format!("{original}/management"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"status":"closed"}))
        .await
        .assert_ok();
    app.post(format!("{original}/actions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Comprobado"}))
        .await
        .assert_ok();
    app.travel(5.days());
    let current = current(&app, &s, s.chamber).await;
    let path = format!("/api/chambers/{}/manual-setpoints", s.chamber);
    let mut body = manual(current["revision"].as_i64().unwrap(), "17");
    body["starts_on"] = json!("2026-12-09");
    body["ends_on"] = json!("2026-12-11");
    let saved = app
        .post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .json();
    app.get(&original)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.status", "closed")
        .assert_json_path("data.fact_status", "superseded")
        .assert_json_count_at("data.recalculation_links", 2)
        .assert_json_path("data.recalculation_links.0.relation", "split");
    body["command_id"] = json!(str::uuid());
    body["expected_revision"] = saved["revision"].clone();
    body["limits"] = current["state"]["nominal"].clone();
    app.post(&path).token(&s.token).json(body).await.assert_ok();
    let active = app
        .get("/api/incidents?fact_status=active")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.status", "open")
        .assert_json_path("data.0.occurred_on", "2026-12-08")
        .json();
    app.get(format!("/api/incidents/{}", active["data"][0]["id"]))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data.recalculation_links", 2)
        .assert_json_path("data.recalculation_links.0.relation", "merged");
    app.get(format!("{original}/actions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.description", "Comprobado");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn age_mismatch_incidents_follow_only_affected_portions_and_new_episodes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let old = receive(&app, &s, s.chamber, "2026-11-20", "10").await;
    let young = receive(&app, &s, s.chamber, "2026-12-07", "5").await;
    confirm(&app, &s, "2026-12-08").await;
    let first = app
        .get(format!("/api/incidents?lot_id={}", young["lot_id"]))
        .token(&s.token)
        .await;
    first
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.category", "setpoint_mismatch");
    assert_eq!(current(&app, &s, s.chamber).await["outside_plan"], true);
    let id = first.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("/api/incidents?lot_id={}", old["lot_id"]))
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
    confirm(&app, &s, "2026-12-08").await;
    app.get(format!("/api/incidents/{id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.fact_status", "ended");
    assert_eq!(current(&app, &s, s.chamber).await["outside_plan"], false);
    receive(&app, &s, s.chamber, "2026-11-19", "4").await;
    confirm(&app, &s, "2026-12-08").await;
    let episodes = app
        .get(format!("/api/incidents?lot_id={}", young["lot_id"]))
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
    let preview = app.patch(path).token(&s.token).json(body.clone()).await;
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
    let path = format!("/api/movements/{}", first["operation_id"]);
    review_post(&app, &s, &path, &mut body).await;
    let response = app.patch(&path).token(&s.token).json(body.clone()).await;
    response.assert_ok();
    let result = response.json();
    assert_eq!(result["replayed_movements"].as_array().unwrap().len(), 3);
    let retry = app.patch(&path).token(&s.token).json(body).await;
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
    let path = format!("/api/movements/{}", first["operation_id"]);
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    assert_eq!(route(&app, &s, &lot).await, before);
    app.assert_database_count("movement_revisions", 0).await;
    body["descendants"] = json!([descendant(&second, Some(s.terminal), Some("2"), Value::Null)]);
    review_post(&app, &s, &path, &mut body).await;
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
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
    let path = format!("/api/movements/{}", first["operation_id"]);
    app.patch(&path)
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
    let response = app.patch(&path).token(&s.token).json(body).await;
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
    let path = format!("/api/movements/{}", first["operation_id"]);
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
    app.patch(&path)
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
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    let other_lot = receive(&app, &s, s.chamber, "2026-12-01", "1").await;
    let foreign = move_to(&app, &s, &other_lot["portion_id"], s.terminal, "1").await;
    body["descendants"] = json!([descendant(&foreign, None, None, Value::Null)]);
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(422);
    body["descendants"] = json!([]);
    body["expected_route_revision"] = json!(1);
    app.patch(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["expected_route_revision"] = before["route_revision"].clone();
    body["descendants"] = json!([descendant(&second, Some(s.terminal), Some("4"), Value::Null)]);
    body["descendants"][0]["expected_revision"] = json!(1);
    app.patch(&path).token(&s.token).json(body).await.assert_status(409);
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
    let path = format!("/api/movements/{}", first["operation_id"]);
    review_post(&app, &s, &path, &mut body).await;
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
    let mut edit = correction(1, Some(s.terminal), Some("5"));
    edit["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    let response = app
        .patch(format!("/api/movements/{}", second["operation_id"]))
        .token(&s.token)
        .json(edit)
        .await;
    response.assert_ok();
    let remaining = response.json()["branches"]["remainder"].clone();
    move_to(&app, &s, &remaining, s.chamber, "1").await;
    let mut body = correction(1, Some(s.other), Some("8"));
    body["expected_route_revision"] = route(&app, &s, &lot).await["route_revision"].clone();
    review_post(&app, &s, &path, &mut body).await;
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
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
