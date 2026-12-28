#[path = "../database/migrations/2026_12_28_162812_reevaluate_fixed_salting_limits.rs"]
mod fixed_salting;
#[path = "support/rules.rs"]
mod rules;
#[path = "support/schedule.rs"]
mod schedule;
#[path = "support/stock.rs"]
mod stock;
use app::actions::{
    api_tokens, chamber_plans, deviation_processing as detector, incidents, plans, production, reading_windows,
    sensor_mappings,
};
use laravel::db;
use laravel::prelude::*;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

struct Setup {
    actor: i64,
    source: i64,
    temperature: i64,
    chamber: i64,
    other: i64,
    terminal: i64,
    lot: i64,
    portion: i64,
    token: String,
}

async fn setup(app: &Application, hours: &str) -> laravel::Result<Setup> {
    setup_lot(app, hours, "villarroya-01-01-406", false).await
}

async fn setup_lot(app: &Application, hours: &str, code: &str, transferred: bool) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T11:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Conditions operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Conditions", false, true, true, 30).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code = {code}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let (chamber, other) = if transferred {
        (other, chamber)
    } else {
        (chamber, other)
    };
    let terminal = db::query!("SELECT id FROM chambers WHERE kind = 'terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ({installation},'Conditions source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    db::query!("INSERT INTO source_epochs(source_id,epoch_key) VALUES ({source},'capture-v1')")
        .insert()
        .await?;
    let mut temperature = 0;
    for metric in ["temperature", "humidity"] {
        let entity = format!("sensor.{metric}");
        let id = db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({source},{entity},{metric},{entity}) RETURNING id").insert_returning_id().await?.unwrap();
        if metric == "temperature" {
            temperature = id;
        }
        sensor_mappings::publish(
            id,
            actor,
            &sensor_mappings::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Installed".into(),
                intervals: vec![sensor_mappings::Interval {
                    chamber_id: chamber,
                    starts_at: None,
                    ends_at: None,
                    position: 1,
                    certainty: sensor_mappings::Certainty::Confirmed,
                    evidence_note: "Installation record".into(),
                }],
            },
        )
        .await?;
    }
    let plan = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "conditions".into(),
            name: "Conditions".into(),
            reason: "Test".into(),
        },
    )
    .await?;
    let stage = json!({"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous(hours)});
    let response = app
        .post(format!("/api/plans/{}/versions", plan.id))
        .token(&token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"title":"Conditions","reason":"Test","steps":[stage]
        }))
        .await;
    response.assert_ok();
    let version = response.json()["id"].as_i64().unwrap();
    if !transferred {
        for target in [chamber, other] {
            schedule::set(target, actor, Some(version)).await?;
        }
    }
    let received = if transferred {
        let response=app.post("/api/lots").token(&token).json(json!({"command_id":str::uuid(),"code":"LOT-CONDITIONS","occurred_on":"2026-11-16","destination_id":chamber,"quantity":"10","reason":"Arrival"})).await;
        response.assert_ok();
        response.json()
    } else {
        stock::place(
            actor,
            chamber,
            "LOT-CONDITIONS",
            "10",
            "2026-12-01".parse()?,
            "2026-12-08".parse()?,
        )
        .await?
    };
    Ok(Setup {
        actor,
        source,
        temperature,
        chamber,
        other,
        terminal,
        lot: received["lot_id"].as_i64().unwrap(),
        portion: received["portion_id"].as_i64().unwrap(),
        token,
    })
}

fn window(metric: &str, value: &str, at: Timestamp) -> Value {
    json!({"entity_key":format!("sensor.{metric}"),"starts_at":at,"sample_count":1,"numeric_count":1,
        "value_sum":value,"minimum":value,"maximum":value,"first_observed_at":at,"last_observed_at":at,
        "unit":if metric=="temperature"{"°C"}else{"%"}})
}
async fn readings(s: &Setup, temperature: Option<&str>) -> laravel::Result<()> {
    let mut windows = vec![];
    for i in 0..144 {
        let at = "2026-12-07T23:00:00Z"
            .parse::<Timestamp>()?
            .checked_add((i * 5).minutes())?;
        windows.push(window("humidity", "70", at));
        if let Some(value) = temperature {
            windows.push(window("temperature", value, at));
        }
    }
    receive(s, windows).await
}
async fn receive(s: &Setup, windows: Vec<Value>) -> laravel::Result<()> {
    for group in windows.chunks(500) {
        reading_windows::receive(s.source,&serde_json::to_vec(&json!({"protocol_version":reading_windows::POLICY,"epoch_key":"capture-v1","generated_at":laravel::now().timestamp(),"lane":"history","windows":group}))?).await?;
    }
    Ok(())
}
async fn correct_temperature(app: &Application, s: &Setup, hour: i64, value: &str) -> laravel::Result<()> {
    app.travel(1.seconds());
    let mut windows = vec![];
    for i in 0..12 {
        let at = "2026-12-07T23:00:00Z"
            .parse::<Timestamp>()?
            .checked_add((hour * 60 + i * 5).minutes())?;
        windows.push(window("temperature", value, at));
    }
    receive(s, windows).await
}
async fn process() -> laravel::Result<()> {
    for _ in 0..20 {
        let Some(claim) = detector::claim().await? else {
            return Ok(());
        };
        let prepared = detector::prepare(&claim).await?;
        assert_eq!(
            detector::publish(&claim, &prepared).await?,
            detector::Outcome::Completed
        );
    }
    panic!("Evaluation did not drain its ready work")
}

async fn temperature_incident(s: &Setup) -> laravel::Result<Value> {
    let rows = incidents::list(Some(s.lot), None, 100).await?;
    for incident in rows["data"].as_array().unwrap() {
        let detail = incidents::show(incident["id"].as_i64().unwrap()).await?;
        if detail["data"]["deviation"]["details"]["metric"] == "temperature"
            && detail["data"]["fact_status"] != "superseded"
        {
            return Ok(detail["data"].clone());
        }
    }
    panic!("No current temperature incident")
}

#[laravel::test]
async fn upgrading_salting_recalculates_past_exposure_before_another_lot_arrives(
    app: Application,
) -> laravel::Result<()> {
    let s = setup_lot(&app, "2", "villarroya-01-01-102", false).await?;
    let mut windows = Vec::new();
    for i in 0..144 {
        let at = "2026-12-07T23:00:00Z"
            .parse::<Timestamp>()?
            .checked_add((i * 5).minutes())?;
        windows.push(window("temperature", if i < 36 { "6" } else { "2.5" }, at));
        windows.push(window("humidity", "80", at));
    }
    receive(&s, windows).await?;
    // The old 4–8 °C plan had already evaluated the first three hours without an alert.
    db::query!(
        "UPDATE deviation_work SET evaluated_generation=input_version, pending_from=NULL,
        evaluated_through='2026-12-08T02:00:00Z' WHERE chamber_id={s.chamber}"
    )
    .update()
    .await?;
    process().await?;
    app.assert_database_count("alerts", 0).await;
    db::transaction(async |tx| fixed_salting::migrate(tx).await).await?;
    process().await?;
    let initial = temperature_incident(&s).await?;
    assert_eq!(initial["fact_status"], "ended");
    app.assert_database_count("alerts", 1).await;
    stock::place(
        s.actor,
        s.chamber,
        "NEW-SALTING",
        "2",
        "2026-12-08".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    process().await?;
    assert_eq!(temperature_incident(&s).await?, initial);
    Ok(())
}

#[laravel::test]
async fn chamber_rules_escalate_recover_and_preserve_managed_sensor_incidents(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    schedule::set(s.chamber, s.actor, None).await?;
    let path = format!("/api/chambers/{}/alert-rule-versions", s.chamber);
    let rules = json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Vigilar sensor",
    "rules":[
        {"key":"early","metric":"temperature","condition":"above","maximum":"8","duration_minutes":5,
            "response":{"recovery_minutes":0,"severity":"warning","open_incident":false}},
        {"key":"persistent","sensor_id":s.temperature,"metric":"temperature","condition":"outside","minimum":"4","maximum":"8","duration_minutes":10,"window_minutes":15,
            "response":{"severity":"error","open_incident":true,"title":"Temperatura elevada","recovery_minutes":10}},
        {"key":"gap","metric":"humidity","condition":"missing","duration_minutes":10,
            "response":{"recovery_minutes":0,"severity":"error","open_incident":false}}
    ]});
    for _ in 0..2 {
        app.post(&path)
            .token(&s.token)
            .json(rules.clone())
            .await
            .assert_ok()
            .assert_json_missing_path("actor_id")
            .assert_json_path("revision", 1);
    }
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_missing_path("data.0.actor_id")
        .assert_json_count_at("data", 1);
    app.travel_to("2026-12-08T11:17:00Z".parse::<Timestamp>()?);
    receive(
        &s,
        vec![
            window("temperature", "9", "2026-12-08T11:05:00Z".parse()?),
            window("temperature", "9", "2026-12-08T11:10:00Z".parse()?),
        ],
    )
    .await?;
    process().await?;
    app.get("/api/alerts?active=true&severity=warning")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.condition", "above");
    app.get("/api/alerts?active=true&severity=error")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.assert_database_count("incidents", 1).await;
    let incident = incidents::list(None, None, 10).await?["data"][0].clone();
    assert_eq!(incident["title"], "Temperatura elevada");
    assert_eq!(incident["category"], "sensor_condition");
    let id = incident["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    app.travel_to("2026-12-08T11:27:00Z".parse::<Timestamp>()?);
    receive(
        &s,
        vec![
            window("temperature", "8", "2026-12-08T11:15:00Z".parse()?),
            window("temperature", "6", "2026-12-08T11:20:00Z".parse()?),
        ],
    )
    .await?;
    process().await?;
    assert_eq!(incidents::show(id).await?["data"]["fact_status"], "active");
    app.travel_to("2026-12-08T11:37:00Z".parse::<Timestamp>()?);
    receive(
        &s,
        vec![
            window("temperature", "7", "2026-12-08T11:25:00Z".parse()?),
            window("temperature", "5", "2026-12-08T11:30:00Z".parse()?),
        ],
    )
    .await?;
    process().await?;
    let ended = incidents::show(id).await?;
    assert_eq!(ended["data"]["status"], "closed");
    assert_eq!(ended["data"]["fact_status"], "ended");
    app.post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Desactivar","rules":[]}))
        .await
        .assert_ok();
    app.travel(5.minutes());
    process().await?;
    app.get("/api/alerts?active=true")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("alerts", 3).await;
    Ok(())
}

async fn relocate_temperature_sensor(s: &Setup, chamber: i64) -> laravel::Result<()> {
    sensor_mappings::publish(
        s.temperature,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Traslado de sonda".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: chamber,
                starts_at: None,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Instalación".into(),
            }],
        },
    )
    .await?;
    Ok(())
}

async fn heat_rules_408(app: &Application) -> laravel::Result<(Setup, i64, Timestamp)> {
    configure_408(
        app,
        &[(15, "warning", false), (30, "error", false), (60, "error", true)],
        10,
    )
    .await
}

async fn configure_408(
    app: &Application,
    levels: &[(i32, &str, bool)],
    recovery: i32,
) -> laravel::Result<(Setup, i64, Timestamp)> {
    let s = setup(app, "8").await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-408'")
        .scalar::<i64>()
        .await?
        .unwrap();
    relocate_temperature_sensor(&s, chamber).await?;
    let rules: Vec<_> = levels.iter()
        .map(|(minutes, severity, open)| {
            json!({
                "key":format!("calor_{minutes}"), "metric":"temperature", "condition":"above", "maximum":"6",
                "duration_minutes":minutes, "response":{"severity":severity,"open_incident":open,"recovery_minutes":recovery}
            })
        })
        .collect();
    let publication = app
        .post(format!("/api/chambers/{chamber}/alert-rule-versions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Simulación 408","rules":rules}))
        .await;
    publication.assert_ok();
    let start = publication.json()["effective_at"]
        .as_str()
        .unwrap()
        .parse::<Timestamp>()?;
    Ok((s, chamber, start))
}

#[laravel::test]
async fn lost_proof_replays_the_possible_exposure_before_the_gap(app: Application) -> laravel::Result<()> {
    let (s, chamber, start) = configure_408(&app, &[(15, "error", true)], 0).await?;
    app.travel_to(start.checked_add(32.minutes())?);
    let mut hot = vec![];
    for m in [0, 5, 15, 20, 25] {
        hot.push(window("temperature", "7", start.checked_add(m.minutes())?));
    }
    receive(&s, hot).await?;
    process().await?;
    app.assert_database_count("incidents", 1).await;
    app.travel(1.seconds());
    receive(&s, vec![window("temperature", "4", start.checked_add(25.minutes())?)]).await?;
    process().await?;
    let path = format!("/api/alerts?chamber_id={chamber}");
    let warning = app.get(&path).token(&s.token).await;
    warning
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.condition", "uncertain");
    let alert = &warning.json()["data"][0];
    let detail = format!("/api/alerts/{}", alert["id"]);
    let before = app.get(&detail).token(&s.token).await;
    before
        .assert_ok()
        .assert_json_path("starts_at", "2026-12-08T11:05:00+00:00")
        .assert_json_path("threshold_at", "2026-12-08T11:20:00+00:00")
        .assert_json_path("ends_at", "2026-12-08T11:30:00+00:00")
        .assert_json_path("details.measured_microseconds", 1_200_000_000);
    db::query!("SELECT request_evaluation({chamber},'epoch')")
        .statement()
        .await?;
    process().await?;
    app.get(&detail).token(&s.token).await.assert_exact_json(before.json());
    Ok(())
}

#[laravel::test]
async fn correcting_only_the_lead_in_does_not_change_a_closed_confirmed_case(app: Application) -> laravel::Result<()> {
    let (s, _, start) = configure_408(&app, &[(15, "error", true)], 0).await?;
    app.travel_to(start.checked_add(37.minutes())?);
    let mut measurements = vec![window("temperature", "4", start.checked_add(30.minutes())?)];
    for m in [0, 5, 15, 20, 25] {
        measurements.push(window("temperature", "7", start.checked_add(m.minutes())?));
    }
    receive(&s, measurements).await?;
    process().await?;
    let id = incidents::list(None, None, 10).await?["data"][0]["id"]
        .as_i64()
        .unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    app.travel(1.seconds());
    receive(
        &s,
        vec![
            window("temperature", "4", start),
            window("temperature", "4", start.checked_add(5.minutes())?),
        ],
    )
    .await?;
    process().await?;
    let case = incidents::show(id).await?;
    assert_eq!(case["data"]["revision"], 2);
    assert_eq!(case["data"]["new_evidence_since_closure"], false);
    assert_eq!(case["data"]["fact_status"], "ended");
    Ok(())
}

#[laravel::test]
async fn later_heat_cannot_mask_a_correction_to_a_closed_case(app: Application) -> laravel::Result<()> {
    let (s, _, start) = configure_408(&app, &[(10, "error", true)], 10).await?;
    app.travel_to(start.checked_add(17.minutes())?);
    let mut hot = vec![];
    for m in [0, 5, 10] {
        hot.push(window("temperature", "7", start.checked_add(m.minutes())?));
    }
    receive(&s, hot).await?;
    process().await?;
    let id = incidents::list(None, None, 10).await?["data"][0]["id"]
        .as_i64()
        .unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    app.travel(5.minutes());
    receive(
        &s,
        vec![
            window("temperature", "4", start.checked_add(10.minutes())?),
            window("temperature", "7", start.checked_add(15.minutes())?),
        ],
    )
    .await?;
    process().await?;
    let case = incidents::show(id).await?;
    assert_eq!(case["data"]["new_evidence_since_closure"], true);
    assert_eq!(
        case["data"]["deviation"]["details"]["measured_microseconds"],
        900_000_000
    );
    Ok(())
}

#[laravel::test]
async fn deleting_a_case_keeps_the_alert_without_a_broken_link(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let case = temperature_incident(&s).await?;
    let alert = &case["deviation"]["id"];
    app.delete(format!("/api/incidents/{}", case["id"]))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Duplicada"}))
        .await
        .assert_ok();
    app.get("/api/alerts")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.incident_id", Value::Null);
    app.get(format!("/api/alerts/{alert}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("incident_id", Value::Null);
    Ok(())
}

#[laravel::test]
async fn delayed_stage_keeps_confirmed_limits_from_madrid_midnight_until_confirmation(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":10,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Older","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}
    ])).await?;
    let path = format!("/api/chambers/{}", s.chamber);
    app.get(format!("{path}/setpoint"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("state.next_stage_on", "2026-12-11");
    confirm_current(&app, &s).await;
    let midnight = "2026-12-10T23:00:00Z".parse::<Timestamp>()?;
    let recorded = midnight.checked_add(2.seconds())?;
    app.travel_to(recorded);
    app::actions::chamber_control::refresh_all().await?;
    app.travel(7.minutes());
    receive(
        &s,
        vec![
            window("temperature", "21", midnight),
            window("humidity", "70", midnight),
        ],
    )
    .await?;
    app.get(format!("{path}/conditions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "outside");
    let times=db::query!("SELECT effective_at,recorded_at FROM effective_setpoint_history WHERE chamber_id={s.chamber} ORDER BY revision DESC LIMIT 1").select_one_as::<(Timestamp,Timestamp)>().await?;
    assert_eq!(times, Some((midnight, recorded)));
    let state = app.get(format!("{path}/setpoint")).token(&s.token).await.json();
    app.travel_to(midnight.checked_add(24.hours().minutes(1))?);
    app.post(format!("{path}/setpoint-confirmations")).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":state["revision"],"step_id":state["state"]["step_id"],"applied_on":"2026-12-11"})).await.assert_ok();
    app.get(format!("{path}/conditions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("outside_minutes_24h", 0)
        .assert_json_path("measured_minutes_24h", 5);
    Ok(())
}

async fn confirm_current(app: &Application, s: &Setup) {
    let path = format!("/api/chambers/{}", s.chamber);
    let state = app
        .get(format!("{path}/setpoint"))
        .token(&s.token)
        .await
        .assert_ok()
        .json();
    app.post(format!("{path}/setpoint-confirmations")).token(&s.token).json(json!({"command_id":str::uuid(),"expected_revision":state["revision"],"step_id":state["state"]["step_id"],"applied_on":state["on"]})).await.assert_ok();
}

#[laravel::test]
async fn historical_manual_reclassifies_existing_windows_without_editing_measurements_or_plan_alerts(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    let at = laravel::now().timestamp();
    app.travel(7.minutes());
    receive(&s, vec![window("temperature", "9", at), window("humidity", "70", at)]).await?;
    process().await?;
    let original = temperature_incident(&s).await?;
    let measured =
        db::query!("SELECT jsonb_agg(to_jsonb(w) ORDER BY sensor_id,starts_at) FROM sensor_reading_windows w")
            .scalar::<Value>()
            .await?;
    app.travel_to("2026-12-09T01:00:00Z".parse::<Timestamp>()?);
    let path = format!("/api/chambers/{}", s.chamber);
    let before = app.get(format!("{path}/conditions")).token(&s.token).await;
    before.assert_ok();
    before.assert_json_path("measured_minutes_24h", 0);
    let state = app.get(format!("{path}/setpoint")).token(&s.token).await.json();
    app.post(format!("{path}/manual-setpoints")).token(&s.token).json(json!({
        "command_id":str::uuid(),"expected_revision":state["revision"],"reason":"Ajuste de ayer","starts_on":"2026-12-08",
        "limits":{"temperature_min":"4","temperature_max":"10","humidity_min":"60","humidity_max":"80"}
    })).await.assert_ok().assert_json_path("state.mode","manual").assert_json_path("state.applied_at",json!(at));
    app.get(format!("{path}/conditions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("outside_minutes_24h", 0)
        .assert_json_path("measured_minutes_24h", 5);
    assert_eq!(
        measured,
        db::query!("SELECT jsonb_agg(to_jsonb(w) ORDER BY sensor_id,starts_at) FROM sensor_reading_windows w")
            .scalar::<Value>()
            .await?
    );
    assert_eq!(temperature_incident(&s).await?["deviation"], original["deviation"]);
    Ok(())
}

#[laravel::test]
async fn historical_manual_is_carried_across_the_exact_publication_time(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    app.travel(1.day().hours(2).minutes(3));
    let switch = laravel::now().timestamp();
    let next=publish_plan(&s,json!([{"name":"New","duration_days":null,"temperature_min":"12","temperature_max":"20","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}])).await?;
    chamber_plans::activate(s.chamber, next, s.actor, str::uuid(), "New plan", switch).await?;
    app.travel(2.days());
    let path = format!("/api/chambers/{}", s.chamber);
    let before = app.get(format!("{path}/setpoint")).token(&s.token).await.json();
    let history = format!("{path}/setpoint-history?limit=1");
    let published = app.get(&history).token(&s.token).await.assert_ok().json()["data"][0].clone();
    app.post(format!("{path}/manual-setpoints")).token(&s.token).json(json!({
        "command_id":str::uuid(),"expected_revision":before["revision"],"reason":"Ajuste anterior","starts_on":"2026-12-09",
        "limits":{"temperature_min":"4","temperature_max":"10","humidity_min":"60","humidity_max":"80"}
    })).await.assert_ok().assert_json_path("state.mode","manual");
    app.get(&history)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.effective_at", published["effective_at"].clone())
        .assert_json_path("data.0.snapshot.applied.temperature_max", "10")
        .assert_json_path("data.0.snapshot.nominal.temperature_max", "20");
    let manual = app.get(format!("{path}/manual-setpoints")).token(&s.token).await;
    manual
        .assert_ok()
        .assert_json_path("data.0.ending", Value::Null)
        .assert_json_path("data.0.nominal.temperature_max", "8");
    assert_eq!(
        app.get(&history).token(&s.token).await.json()["data"][0]["snapshot"]["pending_since"]
            .as_str()
            .unwrap()
            .parse::<Timestamp>()?,
        switch
    );
    Ok(())
}

#[laravel::test]
async fn a_first_occupant_mid_window_leaves_the_interval_unknown(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    app.travel(2.minutes());
    stock::place(
        s.actor,
        s.other,
        "PENDING",
        "5",
        "2026-12-01".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    app.travel(5.minutes());
    app.get(format!("/api/chambers/{}/conditions", s.other))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "unknown")
        .assert_json_path("unknown_minutes_24h", 5);
    Ok(())
}

#[laravel::test]
async fn new_occupants_do_not_hide_a_deviation_but_changed_limits_make_it_unknown(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    confirm_current(&app, &s).await;
    let start = laravel::now().timestamp();
    app.travel(2.minutes());
    let placed = stock::place(
        s.actor,
        s.chamber,
        "SECOND",
        "5",
        "2026-12-01".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    app.travel(5.minutes());
    receive(&s, vec![window("temperature", "9", start)]).await?;
    let path = format!("/api/chambers/{}/conditions", s.chamber);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "outside")
        .assert_json_path("outside_minutes_24h", 5);
    app.post(format!("/api/chambers/{}/manual-setpoints", s.chamber))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":placed["setpoint"]["revision"],"reason":"Cambio de límites",
            "limits":{"temperature_min":"4","temperature_max":"10","humidity_min":"60","humidity_max":"80"}
        }))
        .await
        .assert_ok();
    app.travel(5.minutes());
    receive(&s, vec![window("temperature", "9", start.checked_add(5.minutes())?)]).await?;
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "unknown")
        .assert_json_path("outside_minutes_24h", 5);
    Ok(())
}

#[laravel::test]
async fn later_plan_publication_does_not_revise_an_ended_closed_case(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    correct_temperature(&app, &s, 11, "6").await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "ended");
    let id = incident["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    app.travel(10.minutes());
    let version = publish_plan(&s,json!([{"name":"Next","duration_days":null,"temperature_min":"3","temperature_max":"5","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}])).await?;
    chamber_plans::activate(
        s.chamber,
        version,
        s.actor,
        str::uuid(),
        "Prueba",
        laravel::now().timestamp(),
    )
    .await?;
    process().await?;
    let case = incidents::show(id).await?;
    assert_eq!(case["data"]["revision"], 2);
    assert_eq!(case["data"]["new_evidence_since_closure"], false);
    Ok(())
}

#[laravel::test]
async fn chamber_408_escalates_sustained_heat_and_recovers_without_closing_the_case(
    app: Application,
) -> laravel::Result<()> {
    let (s, chamber, start) = heat_rules_408(&app).await?;
    let path = format!("/api/alerts?active=true&chamber_id={chamber}");
    for minute in (5..=70).step_by(5) {
        app.travel_to(start.checked_add((minute + 2).minutes())?);
        let value = if minute <= 60 { "7" } else { "4.5" };
        receive(
            &s,
            vec![window("temperature", value, start.checked_add((minute - 5).minutes())?)],
        )
        .await?;
        process().await?;
        let active = app.get(&path).token(&s.token).await;
        active.assert_ok();
        let data = active.json();
        let alerts = data["data"].as_array().unwrap();
        let count = |severity: &str| alerts.iter().filter(|a| a["severity"] == severity).count();
        assert_eq!(count("warning"), usize::from((15..70).contains(&minute)));
        assert_eq!(
            count("error"),
            match minute {
                30..60 => 1,
                60..70 => 2,
                _ => 0,
            }
        );
        app.assert_database_count("incidents", if minute >= 60 { 1 } else { 0 })
            .await;
    }
    let cases = incidents::list(None, None, 10).await?;
    let case = &cases["data"][0];
    assert_eq!(case["chamber_id"], chamber);
    assert_eq!(case["fact_status"], "ended");
    assert_eq!(case["status"], "open");
    Ok(())
}

#[laravel::test]
async fn chamber_408_correction_preserves_the_operators_decision_and_original_evidence(
    app: Application,
) -> laravel::Result<()> {
    let (s, _, start) = heat_with_gap_408(&app).await?;
    let gap = |value: &str| -> laravel::Result<_> {
        Ok(vec![
            window("temperature", value, start.checked_add(25.minutes())?),
            window("temperature", value, start.checked_add(30.minutes())?),
        ])
    };
    receive(&s, gap("7")?).await?;
    process().await?;
    let cases = app.get("/api/incidents").token(&s.token).await;
    cases.assert_ok().assert_json_count_at("data", 1);
    let path = format!("/api/incidents/{}", cases.json()["data"][0]["id"]);
    let original = app.get(&path).token(&s.token).await.json();
    let note = "Revisada la sonda de la 408.";
    app.post(format!("{path}/actions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":note}))
        .await
        .assert_ok();
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"status":"closed"}))
        .await
        .assert_ok();
    app.travel(1.hours());
    receive(&s, gap("4.5")?).await?;
    process().await?;
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.status", "closed")
        .assert_json_path("data.fact_status", "superseded");
    app.get(format!("{path}/actions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.description", note);
    let history = app.get(format!("{path}/revisions")).token(&s.token).await;
    history
        .assert_ok()
        .assert_json_count_at("data", 3)
        .assert_json_path("data.1.status", "closed")
        .assert_json_path("data.2.fact_status", "active");
    assert_eq!(
        history.json()["data"][2]["deviation_evidence"],
        original["data"]["deviation"]
    );
    app.assert_database_count("incidents", 1).await;
    Ok(())
}

#[laravel::test]
async fn chamber_408_recovered_heat_confirms_one_case_even_after_redelivery(app: Application) -> laravel::Result<()> {
    let (s, chamber, start) = heat_with_gap_408(&app).await?;
    let recovered = vec![
        window("temperature", "7", start.checked_add(25.minutes())?),
        window("temperature", "7", start.checked_add(30.minutes())?),
    ];
    for _ in 0..2 {
        receive(&s, recovered.clone()).await?;
        process().await?;
        app.assert_database_count("incidents", 1).await;
        app.assert_database_count("incident_revisions", 1).await;
    }
    let cases = incidents::list(None, None, 10).await?;
    let case = incidents::show(cases["data"][0]["id"].as_i64().unwrap()).await?;
    let alert = &case["data"]["deviation"];
    assert_eq!(alert["chamber_id"], chamber);
    assert_eq!(
        alert["threshold_at"].as_str().unwrap().parse::<Timestamp>()?,
        start.checked_add(60.minutes())?
    );
    assert_eq!(alert["details"]["measured_microseconds"], 3_600_000_000_i64);
    assert_eq!(alert["details"]["unknown_microseconds"], 0);
    app.get(format!("/api/alerts?chamber_id={chamber}&condition=uncertain"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    Ok(())
}

#[laravel::test]
async fn chamber_408_recovered_normal_values_split_the_heat_into_two_short_warnings(
    app: Application,
) -> laravel::Result<()> {
    let (s, chamber, start) = heat_with_gap_408(&app).await?;
    receive(
        &s,
        vec![
            window("temperature", "4.5", start.checked_add(25.minutes())?),
            window("temperature", "4.5", start.checked_add(30.minutes())?),
        ],
    )
    .await?;
    process().await?;
    app.get(format!("/api/alerts?chamber_id={chamber}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.severity", "warning")
        .assert_json_path("data.0.condition", "above")
        .assert_json_path("data.0.active", true)
        .assert_json_path("data.1.severity", "warning")
        .assert_json_path("data.1.condition", "above")
        .assert_json_path("data.1.active", false);
    app.assert_database_count("incidents", 0).await;
    Ok(())
}

async fn heat_with_gap_408(app: &Application) -> laravel::Result<(Setup, i64, Timestamp)> {
    let (s, chamber, start) = heat_rules_408(app).await?;
    app.travel_to(start.checked_add(62.minutes())?);
    let mut measured = vec![];
    for minute in (0..60).step_by(5).filter(|m| !(25..35).contains(m)) {
        measured.push(window("temperature", "7", start.checked_add(minute.minutes())?));
    }
    receive(&s, measured).await?;
    process().await?;
    app.get(format!(
        "/api/sensors/{}/quality?from={start}&to={}",
        s.temperature,
        start.checked_add(60.minutes())?
    ))
    .token(&s.token)
    .await
    .assert_ok()
    .assert_json_count_at("data", 1)
    .assert_json_path("data.0.windows", 2)
    .assert_json_path("data.0.needs_recovery", true);
    let path = format!("/api/alerts?chamber_id={chamber}&active=true");
    app.get(format!("{path}&condition=uncertain"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get(format!("{path}&severity=error"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("incidents", 0).await;
    Ok((s, chamber, start))
}

#[laravel::test]
async fn empty_chamber_distinguishes_invalid_samples_from_missing_values(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    relocate_temperature_sensor(&s, s.other).await?;
    app.get("/api/alert-conditions")
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("measurement_minutes", 5)
        .assert_json_count_at("plan_rules", 2)
        .assert_json_path("plan_rules.0.response.open_incident", true)
        .assert_json_count_at("conditions", 5);
    let rules: Vec<_> = ["missing", "invalid"]
        .into_iter()
        .map(|condition| {
            json!({
                "key":condition,"metric":"temperature","condition":condition,"duration_minutes":5,
                "response":{"recovery_minutes":0,"severity":"warning","open_incident":condition=="invalid"}
            })
        })
        .collect();
    app.post(format!("/api/chambers/{}/alert-rule-versions", s.other))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Sin lotes","rules":rules}))
        .await
        .assert_ok();
    process().await?;
    app.travel(12.minutes());
    let mut mixed = window("temperature", "6", "2026-12-08T11:05:00Z".parse()?);
    mixed["sample_count"] = json!(2);
    receive(&s, vec![mixed]).await?;
    process().await?;
    let path = format!("/api/alerts?active=true&chamber_id={}", s.other);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.condition", "invalid")
        .assert_json_path("data.0.sensor_id", s.temperature);
    let incident = incidents::list(None, None, 10).await?["data"][0].clone();
    assert_eq!(incident["category"], "coverage_gap");
    assert_eq!(incident["lots"], json!([]));
    app.travel(5.minutes());
    process().await?;
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.condition", "missing");
    app.assert_database_count("incidents", 1).await;
    Ok(())
}

#[laravel::test]
async fn rule_publications_reject_invalid_ambiguous_stale_or_unauthorized_changes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    let path = format!("/api/chambers/{}/alert-rule-versions", s.other);
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 30).await?;
    let rule = json!({"key":"quiet","metric":"temperature","condition":"missing","duration_minutes":15,"response":{"recovery_minutes":0,"severity":"warning","open_incident":true}});
    let body = json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Configurar","rules":[rule]});
    app.post(&path).token(&read).json(body.clone()).await.assert_status(403);
    for (field, value) in [
        ("maximum", json!("4")),
        ("duration_minutes", json!(0)),
        ("condition", json!("other")),
        ("window_minutes", json!(10)),
    ] {
        let mut bad = body.clone();
        bad["rules"][0][field] = value;
        app.post(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    app.post(&path).token(&s.token).json(body.clone()).await.assert_ok();
    let mut stale = body.clone();
    stale["command_id"] = json!(str::uuid());
    app.post(&path).token(&s.token).json(stale).await.assert_status(409);
    let mut different = body;
    different["rules"] = json!([]);
    app.post(&path).token(&s.token).json(different).await.assert_status(409);
    Ok(())
}

#[laravel::test]
async fn plan_response_can_warn_without_opening_a_case(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([{"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80",
        "rules":[{"metric":"temperature","mode":"continuous","permitted_below":"0","permitted_above":"0","duration_hours":"0.25",
            "response":{"recovery_minutes":0,"severity":"warning","open_incident":false,"title":"Revisar temperatura"}},
            {"metric":"humidity","mode":"continuous","permitted_below":"0","permitted_above":"0","response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"2"}]}])).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    app.get(format!("/api/alerts?lot_id={}", s.lot))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.severity", "warning")
        .assert_json_path("data.0.threshold_at", "2026-12-07T23:15:00+00:00");
    app.assert_database_count("incidents", 0).await;
    Ok(())
}

#[laravel::test]
async fn silence_is_unknown_and_late_measurements_confirm_one_compact_episode(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, None).await?;
    process().await?;
    app.assert_database_count("incidents", 0).await;
    app.get(format!(
        "/api/sensors/{}/deviations?from=2026-12-07T23:00:00Z&to=2026-12-08T11:00:00Z&minimum=4&maximum=8&duration_hours=8",
        s.temperature
    ))
    .token(&s.token)
    .await
    .assert_ok()
    .assert_json_path("unknown_microseconds", 43_200_000_000_i64)
    .assert_json_count_at("episodes", 0);
    readings(&s, Some("9")).await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "active");
    assert_eq!(incident["deviation"]["threshold_at"], "2026-12-08T07:00:00+00:00");
    assert_eq!(
        incident["deviation"]["details"]["measured_microseconds"],
        42_900_000_000_i64
    );
    assert_eq!(incident["deviation"]["details"]["unknown_microseconds"], 0);
    assert_eq!(incident["lots"][0]["id"], s.lot);
    app.assert_database_count("incidents", 1).await;
    let alert = incident["deviation"]["id"].as_i64().unwrap();
    app.get(format!("/api/alerts/{alert}/measurements?limit=5"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 5)
        .assert_json_path("basis", "current_canonical_windows");
    app.get(format!("/api/chambers/{}/conditions", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("active_alerts", 1)
        .assert_json_path("processing.pending_input_changes", false);
    app.get(format!("/api/alerts/{alert}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("details.rule.minimum", "4");
    app.get(format!("/api/alerts/{alert}"))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    let revision = incident["revision_id"].as_i64().unwrap();
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE incident_revisions SET deviation_evidence = '{{}}'::jsonb WHERE id = {revision}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
    app.travel(2.minutes());
    process().await?;
    app.assert_database_count("alerts", 1).await;
    assert_eq!(
        temperature_incident(&s).await?["deviation"]["details"]["measured_microseconds"],
        43_200_000_000_i64
    );
    app.assert_database_count("incident_revisions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn full_replay_agrees_with_incremental_processing_after_downtime_and_late_corrections(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([{"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80",
        "rules":[{"metric":"temperature","mode":"cumulative","permitted_below":"0","permitted_above":"0","duration_hours":"0.5","window_hours":"1",
            "response":{"severity":"warning","open_incident":false,"recovery_minutes":10}},
            {"metric":"temperature","mode":"continuous","permitted_below":"0","permitted_above":"0","response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"2"},
            {"metric":"humidity","mode":"continuous","permitted_below":"0","permitted_above":"0","response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"1"}]}])).await?;
    readings(&s, Some("9")).await?;
    correct_temperature(&app, &s, 0, "6").await?;
    for at in [
        "2026-12-08T00:27Z",
        "2026-12-08T00:32Z",
        "2026-12-08T02:02Z",
        "2026-12-08T11:02Z",
    ] {
        app.travel_to(at.parse::<Timestamp>()?);
        process().await?;
    }
    app.assert_database_count("alerts", 2).await;
    app.assert_database_count("incident_revisions", 1).await;
    app.assert_database_count("alert_corrections", 0).await;
    let original = temperature_incident(&s).await?;
    app.travel(72.hours());
    process().await?;
    let after = temperature_incident(&s).await?;
    assert_eq!(after["id"], original["id"]);
    assert_eq!(
        after["deviation"]["details"]["unknown_microseconds"],
        72 * 3_600_000_000_i64
    );
    for hour in [None, Some(12), Some(5)] {
        if let Some(hour) = hour {
            correct_temperature(&app, &s, hour, "6").await?;
            process().await?;
        }
        let evidence = async || {
            db::query!(
                "SELECT jsonb_build_object(
            'alerts',(SELECT jsonb_agg(a ORDER BY id) FROM alerts a),
            'revisions',(SELECT count(*) FROM incident_revisions),
            'corrections',(SELECT count(*) FROM alert_corrections))"
            )
            .scalar::<Value>()
            .await
        };
        let incremental = evidence().await?;
        db::query!("SELECT request_evaluation({s.chamber},'epoch')")
            .statement()
            .await?;
        process().await?;
        assert_eq!(evidence().await?, incremental);
    }
    Ok(())
}

#[laravel::test]
async fn threshold_waits_for_the_grace_period_without_another_report(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    app.travel_to("2026-12-08T07:01:59Z".parse::<Timestamp>()?);
    process().await?;
    app.assert_database_count("incidents", 0).await;
    app.travel_to("2026-12-08T07:02:00Z".parse::<Timestamp>()?);
    process().await?;
    app.assert_database_count("incidents", 1).await;
    Ok(())
}

#[laravel::test]
async fn recovery_keeps_the_same_incident_and_preserves_closed_management_and_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let first = temperature_incident(&s).await?;
    let id = first["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    incidents::action(id, s.actor, str::uuid(), None, "Se revisó el lote.").await?;
    app.travel_to("2026-12-08T11:30:00Z".parse::<Timestamp>()?);
    receive(
        &s,
        vec![
            window("temperature", "8", "2026-12-08T11:00:00Z".parse()?),
            window("humidity", "70", "2026-12-08T11:00:00Z".parse()?),
        ],
    )
    .await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["id"], id);
    assert_eq!(incident["status"], "closed");
    assert_eq!(incident["fact_status"], "ended");
    assert!(incident.get("responsible_actor_id").is_none());
    assert_eq!(
        incidents::actions(id, None, 50).await?["data"][0]["description"],
        "Se revisó el lote."
    );
    assert_eq!(incident["deviation"]["ends_at"], "2026-12-08T11:00:00+00:00");
    Ok(())
}

#[laravel::test]
async fn late_good_data_retracts_a_false_incident_without_erasing_its_history(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?;
    app.travel(1.seconds());
    readings(&s, Some("6")).await?;
    process().await?;
    let id = original["id"].as_i64().unwrap();
    let revised = incidents::show(id).await?;
    assert_eq!(revised["data"]["fact_status"], "superseded");
    let history = incidents::history(id, None, 50).await?;
    assert_eq!(history["data"][1]["fact_status"], "active");
    app.assert_database_count("incidents", 1).await;
    assert_eq!(history["data"][1]["deviation_evidence"], original["deviation"]);
    Ok(())
}

#[laravel::test]
async fn corrected_data_can_split_and_merge_incidents_without_moving_human_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?["id"].as_i64().unwrap();
    incidents::action(
        original,
        s.actor,
        str::uuid(),
        None,
        "Actuación sobre el hecho original.",
    )
    .await?;
    correct_temperature(&app, &s, 5, "6").await?;
    process().await?;
    let old = incidents::show(original).await?;
    assert_eq!(old["data"]["fact_status"], "superseded");
    assert_eq!(old["data"]["recalculation_links"].as_array().unwrap().len(), 2);
    assert!(
        old["data"]["recalculation_links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["relation"] == "split")
    );
    correct_temperature(&app, &s, 5, "9").await?;
    process().await?;
    let merged = temperature_incident(&s).await?;
    assert_ne!(merged["id"], original);
    assert_eq!(merged["recalculation_links"].as_array().unwrap().len(), 2);
    assert!(
        merged["recalculation_links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["relation"] == "merged")
    );
    assert_eq!(
        incidents::actions(original, None, 50).await?["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        incidents::actions(merged["id"].as_i64().unwrap(), None, 50).await?["data"],
        json!([])
    );
    Ok(())
}

#[laravel::test]
async fn stale_inputs_and_expired_or_replaced_leases_cannot_publish(app: Application) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    readings(&s, Some("6")).await?;
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    app.travel_to("2026-12-08T11:06:00Z".parse::<Timestamp>()?);
    let replacement = detector::claim().await?.unwrap();
    assert!(replacement.lease_token > claim.lease_token);
    assert_eq!(
        detector::publish(&claim, &prepared).await?,
        detector::Outcome::LostLease
    );
    let prepared = detector::prepare(&replacement).await?;
    assert_eq!(
        detector::publish(&replacement, &prepared).await?,
        detector::Outcome::Completed
    );
    Ok(())
}

async fn destination_readings(s: &Setup) -> laravel::Result<()> {
    let sensor=db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({s.source},'sensor.destination','temperature','Destination') RETURNING id").insert_returning_id().await?.unwrap();
    sensor_mappings::publish(
        sensor,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 0,
            reason: "Destination".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: s.other,
                starts_at: None,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installation".into(),
            }],
        },
    )
    .await?;
    let start = "2026-12-08T23:00:00Z".parse::<Timestamp>()?;
    let mut windows = vec![];
    for i in 0..36 {
        let mut v = window("temperature", "12", start.checked_add((5 * i).minutes())?);
        v["entity_key"] = json!("sensor.destination");
        windows.push(v);
    }
    receive(s, windows).await
}

#[laravel::test]
async fn movement_corrections_recalculate_both_chambers_and_finalization_ends_exposure(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
    destination_readings(&s).await?;
    let moved = production::move_portion(
        s.portion,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "4".into(),
            destination_id: s.other,
            occurred_on: "2026-12-09".parse()?,
            next_reference_lot_id: None,
            reason: "Split".into(),
        },
    )
    .await?;
    process().await?;
    let destination = db::query!(
        "SELECT id FROM incidents WHERE chamber_id = {s.other} AND category = 'measured_deviation' ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let source = db::query!("SELECT id FROM incidents WHERE chamber_id = {s.chamber} AND category = 'measured_deviation' ORDER BY id LIMIT 1").scalar::<i64>().await?.unwrap();
    assert_eq!(incidents::show(source).await?["data"]["fact_status"], "active");
    let response=app.patch(format!("/api/movements/{}",moved["operation_id"])).token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":2,"status":"cancelled","reason":"Incorrect movement"})).await;
    response.assert_ok();
    let correction = response.json();
    process().await?;
    let withdrawn = incidents::show(destination).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    assert!(
        withdrawn["data"]["deviation"]["details"]["withdrawal_authority"]["movement_revision_ids"]
            .as_array()
            .unwrap()
            .contains(&correction["revision_id"])
    );
    let restored = correction["portion_ids"][0].as_i64().unwrap();
    production::move_portion(
        restored,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "10".into(),
            destination_id: s.terminal,
            occurred_on: "2026-12-09".parse()?,
            next_reference_lot_id: None,
            reason: "Finished".into(),
        },
    )
    .await?;
    process().await?;
    let ended = incidents::show(source).await?;
    assert_eq!(ended["data"]["fact_status"], "ended");
    assert_eq!(ended["data"]["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    Ok(())
}

#[laravel::test]
async fn replaying_an_ancestor_recalculates_historical_stays_and_retracts_descendant_exposure(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "2").await?;
    app.travel_to("2026-12-11T12:00:00Z".parse::<Timestamp>()?);
    readings(&s, Some("9")).await?;
    destination_readings(&s).await?;
    let moved = production::move_portion(
        s.portion,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "10".into(),
            destination_id: s.other,
            occurred_on: "2026-12-09".parse()?,
            next_reference_lot_id: None,
            reason: "Transfer".into(),
        },
    )
    .await?;
    production::move_portion(
        moved["moved_portion_id"].as_i64().unwrap(),
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "10".into(),
            destination_id: s.terminal,
            occurred_on: "2026-12-10".parse()?,
            next_reference_lot_id: None,
            reason: "Finished".into(),
        },
    )
    .await?;
    process().await?;
    let destination = db::query!(
        "SELECT id FROM incidents WHERE chamber_id = {s.other} AND category = 'measured_deviation' ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let source_id = db::query!("SELECT id FROM incidents WHERE chamber_id = {s.chamber} AND category = 'measured_deviation' ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let source = incidents::show(source_id).await?;
    assert_eq!(source["data"]["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    let before = incidents::show(destination).await?;
    let original = &before["data"]["deviation_evidence"];
    incidents::action(
        destination,
        s.actor,
        str::uuid(),
        None,
        "Revisión anterior del recorrido.",
    )
    .await?;
    let route = app.get(format!("/api/lots/{}/route", s.lot)).token(&s.token).await;
    route.assert_ok();
    let path = format!("/api/movements/{}", moved["operation_id"]);
    let mut input = json!({
        "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],
        "status":"corrected","destination_id":s.other,"quantity":"10","occurred_on":"2026-12-10","reason":"Correct arrival day"
    });
    let preview = app.patch(&path).token(&s.token).json(input.clone()).await;
    preview.assert_ok().assert_json_path("review_required", true);
    input["reviewed_changes"] = preview.json()["changes"].clone();
    let response = app.patch(&path).token(&s.token).json(input).await;
    response.assert_ok();
    process().await?;
    let withdrawn = incidents::show(destination).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    assert_eq!(
        incidents::actions(destination, None, 50).await?["data"][0]["description"],
        "Revisión anterior del recorrido."
    );
    assert_eq!(
        &incidents::history(destination, None, 50).await?["data"][1]["deviation_evidence"],
        original
    );
    let updated = incidents::show(source_id).await?;
    assert_eq!(updated["data"]["deviation"]["ends_at"], "2026-12-09T23:00:00+00:00");
    for revision in response.json()["replayed_movements"].as_array().unwrap() {
        assert!(
            updated["data"]["deviation"]["details"]["authority"]["movement_revision_ids"]
                .as_array()
                .unwrap()
                .contains(&revision["revision_id"])
        );
    }
    Ok(())
}

async fn replace_plan(s: &Setup, steps: Value) -> laravel::Result<()> {
    let version = publish_plan(s, steps).await?;
    schedule::starting(s.chamber, s.actor, Some(version), "2026-12-08").await?;
    Ok(())
}

async fn publish_plan(s: &Setup, steps: Value) -> laravel::Result<i64> {
    let plan = db::query!("SELECT id FROM plans WHERE code = 'conditions'")
        .scalar::<i64>()
        .await?
        .unwrap();
    plans::publish(
        plan,
        s.actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 1,
            title: "Updated conditions".into(),
            reason: "Test policy".into(),
            steps: serde_json::from_value(steps)?,
        },
    )
    .await
}

#[laravel::test]
async fn origin_corrections_invalidate_stale_calculations_and_pin_lot_versions_without_erasing_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup_lot(&app, "8", "villarroya-01-01-406", true).await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":25,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Older","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}
    ])).await?;
    readings(&s, Some("6")).await?;
    process().await?;
    app.assert_database_count("incidents", 0).await;
    app.travel(2.minutes());
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    let route = app.get(format!("/api/lots/{}/route", s.lot)).token(&s.token).await;
    route.assert_ok();
    let response = app
        .patch(format!("/api/lots/{}/intake", s.lot))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],
            "received_on":"2026-11-10","reason":"Correct origin date"
        }))
        .await;
    response.assert_ok();
    let correction = response.json();
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    process().await?;
    let detected = temperature_incident(&s).await?;
    let id = detected["id"].as_i64().unwrap();
    assert!(
        detected["deviation"]["details"]["authority"]["lot_revision_ids"]
            .as_array()
            .unwrap()
            .contains(&correction["lot_revision"]["revision_id"])
    );
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    incidents::action(id, s.actor, str::uuid(), None, "Se revisó la documentación de origen.").await?;
    app.patch(format!("/api/lots/{}/intake", s.lot))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":1,"expected_route_revision":correction["route_revision"],
            "received_on":"2026-11-16","reason":"Restore documented origin"
        }))
        .await
        .assert_ok();
    process().await?;
    let retracted = incidents::show(id).await?;
    assert_eq!(retracted["data"]["fact_status"], "superseded");
    assert_eq!(retracted["data"]["status"], "closed");
    assert_eq!(
        incidents::actions(id, None, 50).await?["data"][0]["description"],
        "Se revisó la documentación de origen."
    );
    assert_eq!(
        incidents::history(id, None, 50).await?["data"][2]["deviation_evidence"],
        detected["deviation"]
    );
    Ok(())
}

#[laravel::test]
async fn corrected_origin_recalculates_finished_lot_exposure_in_former_chambers(
    app: Application,
) -> laravel::Result<()> {
    let s = setup_lot(&app, "8", "villarroya-01-01-406", true).await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":25,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Older","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}
    ])).await?;
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
    let start: Timestamp = "2026-12-07T23:00:00Z".parse()?;
    let mut reports = Vec::new();
    for i in 0..288 {
        let at = start.checked_add((i * 5).minutes())?;
        reports.push(window("temperature", "6", at));
        reports.push(window("humidity", "70", at));
    }
    receive(&s, reports).await?;
    production::move_portion(
        s.portion,
        s.actor,
        &production::Movement {
            command_id: str::uuid(),
            quantity: "10".into(),
            destination_id: s.terminal,
            occurred_on: "2026-12-09".parse()?,
            next_reference_lot_id: None,
            reason: "Finished".into(),
        },
    )
    .await?;
    process().await?;
    app.assert_database_count("incidents", 0).await;
    let route = app.get(format!("/api/lots/{}/route", s.lot)).token(&s.token).await;
    route.assert_ok();
    let path = format!("/api/lots/{}/intake", s.lot);
    let mut body = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],"received_on":"2026-11-10","reason":"Origin correction after completion"});
    let review = app.patch(&path).token(&s.token).json(body.clone()).await;
    review.assert_ok().assert_json_path("review_required", true);
    body["reviewed_changes"] = review.json()["changes"].clone();
    app.patch(&path).token(&s.token).json(body).await.assert_ok();
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "ended");
    assert_eq!(incident["deviation"]["starts_at"], "2026-12-07T23:00:00+00:00");
    assert_eq!(incident["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    assert_eq!(incident["lots"][0]["code"], "LOT-CONDITIONS");
    app.get(format!("/api/lots/{}", s.lot))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("finished", true);
    Ok(())
}

#[laravel::test]
async fn cumulative_rules_use_an_exact_sliding_window_and_recover_when_the_old_bad_time_leaves(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([{"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80",
        "rules":[{"metric":"temperature","mode":"cumulative","permitted_below":"0","permitted_above":"0","response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"2","window_hours":"4"},
            {"metric":"humidity","mode":"continuous","permitted_below":"0","permitted_above":"0","response":{"severity":"error","open_incident":true,"recovery_minutes":0},"duration_hours":"8","window_hours":null}]}])).await?;
    readings(&s, Some("6")).await?;
    correct_temperature(&app, &s, 0, "9").await?;
    correct_temperature(&app, &s, 2, "9").await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "ended");
    assert_eq!(incident["deviation"]["threshold_at"], "2026-12-08T02:00:00+00:00");
    assert_eq!(incident["deviation"]["ends_at"], "2026-12-08T03:00:00.000001+00:00");
    assert_eq!(
        incident["deviation"]["details"]["measured_microseconds"],
        7_200_000_000_i64
    );
    Ok(())
}

#[laravel::test]
async fn each_lot_is_compared_to_its_natural_stage_instead_of_the_governing_lots_setpoint(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":5,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Older","duration_days":null,"temperature_min":"10","temperature_max":"14","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}
    ])).await?;
    let young = stock::place(
        s.actor,
        s.chamber,
        "YOUNG",
        "5",
        "2026-12-08".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    readings(&s, Some("6")).await?;
    process().await?;
    let old = temperature_incident(&s).await?;
    assert_eq!(old["lots"][0]["id"], s.lot);
    let young_incidents = incidents::list(Some(young["lot_id"].as_i64().unwrap()), None, 100).await?;
    assert!(
        young_incidents["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["category"] != "measured_deviation")
    );
    Ok(())
}

#[laravel::test]
async fn all_mapped_sensors_are_required_and_a_good_sensor_does_not_hide_a_missing_one(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("6")).await?;
    let second = db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({s.source},'sensor.second','temperature','Second position') RETURNING id")
        .insert_returning_id().await?.unwrap();
    sensor_mappings::publish(
        second,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 0,
            reason: "Second position".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: s.chamber,
                starts_at: None,
                ends_at: None,
                position: 2,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installation".into(),
            }],
        },
    )
    .await?;
    process().await?;
    app.assert_database_count("incidents", 0).await;
    let context = app::actions::deviation_context::build(s.chamber, laravel::now().timestamp()).await?;
    let stream = context.streams.values().find(|v| v.metric == "temperature").unwrap();
    assert_eq!(stream.intervals[0].mapping_revision_ids.len(), 2);
    assert!(
        stream
            .intervals
            .iter()
            .all(|i| i.state == app::actions::conditions::State::Unknown)
    );
    app.travel(1.seconds());
    readings(&s, Some("9")).await?;
    process().await?;
    assert_eq!(temperature_incident(&s).await?["fact_status"], "active");
    Ok(())
}

#[laravel::test]
async fn fixed_sensor_windows_cover_the_stay_before_the_mapping_was_registered(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "0.25").await?;
    readings(&s, Some("12")).await?;
    sensor_mappings::publish(
        s.temperature,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Confirm placement".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: s.chamber,
                starts_at: None,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Verified placement".into(),
            }],
        },
    )
    .await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    let context = json!(app::actions::deviation_context::build(s.chamber, laravel::now().timestamp()).await?);
    let scope = incident["scope_key"].as_str().unwrap();
    let intervals = context["streams"][scope]["intervals"].as_array().unwrap();
    assert_eq!(intervals[0]["state"], "measured_outside");
    assert_eq!(intervals[0]["mapping_revision_ids"].as_array().unwrap().len(), 1);
    Ok(())
}

#[laravel::test]
async fn natural_stage_changes_end_the_previous_rule_at_madrid_midnight_and_restart_its_successor(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    replace_plan(&s,json!([
        {"name":"First","duration_days":8,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")},
        {"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80","rules":rules::continuous("8")}
    ])).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?["id"].as_i64().unwrap();
    app.travel_to("2026-12-08T23:02:00Z".parse::<Timestamp>()?);
    process().await?;
    let ended = incidents::show(original).await?;
    assert_eq!(ended["data"]["fact_status"], "ended");
    assert_eq!(ended["data"]["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    app.travel_to("2026-12-09T08:00:00Z".parse::<Timestamp>()?);
    let mut windows = vec![];
    for i in 0..96 {
        windows.push(window(
            "temperature",
            "9",
            "2026-12-08T23:00:00Z"
                .parse::<Timestamp>()?
                .checked_add((i * 5).minutes())?,
        ));
    }
    receive(&s, windows).await?;
    process().await?;
    let next = temperature_incident(&s).await?;
    assert_ne!(next["id"], original);
    assert_eq!(next["deviation"]["threshold_at"], "2026-12-09T07:00:00+00:00");
    assert_eq!(
        incidents::show(original).await?["data"]["revision"],
        ended["data"]["revision"]
    );
    Ok(())
}

#[laravel::test]
async fn withdrawing_mappings_or_plans_keeps_the_authority_for_absence_and_retractions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    let mapping = sensor_mappings::publish(
        s.temperature,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Withdraw uncertain attribution".into(),
            intervals: vec![],
        },
    )
    .await?;
    process().await?;
    let withdrawn = incidents::show(incident["id"].as_i64().unwrap()).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    assert!(
        withdrawn["data"]["deviation"]["details"]["withdrawal_authority"]["mapping_revision_ids"]
            .as_array()
            .unwrap()
            .contains(&json!(mapping))
    );
    let calendar = schedule::set(s.chamber, s.actor, None).await?;
    process().await?;
    let withdrawn = incidents::show(incident["id"].as_i64().unwrap()).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    let calculation = json!(app::actions::deviation_context::build(s.chamber, laravel::now().timestamp()).await?);
    assert_eq!(calculation["authority"]["plan_revision_id"], calendar);
    assert_eq!(calculation["unassigned"][0]["reason"], "no_plan");
    Ok(())
}

#[laravel::test]
async fn retrospective_reappearances_link_previous_evidence_and_closed_incidents_flag_new_facts(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, "8").await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?;
    let id = original["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), 1, "closed").await?;
    assert_eq!(incidents::show(id).await?["data"]["new_evidence_since_closure"], false);
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    process().await?;
    let updated = incidents::show(id).await?;
    assert_eq!(updated["data"]["status"], "closed");
    assert_eq!(updated["data"]["new_evidence_since_closure"], true);
    let version = chamber_plans::resolve_at(s.chamber, laravel::now().timestamp())
        .await?
        .plan_version_id
        .unwrap();
    schedule::set(s.chamber, s.actor, None).await?;
    process().await?;
    assert_eq!(incidents::show(id).await?["data"]["fact_status"], "superseded");
    schedule::set(s.chamber, s.actor, Some(version)).await?;
    process().await?;
    let reappeared = temperature_incident(&s).await?;
    assert_ne!(reappeared["id"], id);
    assert!(
        reappeared["recalculation_links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["previous_incident_id"] == id && link["next_incident_id"] == reappeared["id"])
    );
    assert_eq!(incidents::show(id).await?["data"]["status"], "closed");
    Ok(())
}
