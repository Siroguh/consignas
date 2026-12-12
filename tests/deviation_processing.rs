use app::actions::{
    api_tokens, chamber_plans, deviation_processing as detector, incidents, ingestion, ingestion_processing,
    movement_revisions, plans, production, sensor_mappings,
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

async fn setup(app: &Application, hours: Option<&str>) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T11:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Conditions operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Conditions", false, true, true, 30).await?;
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
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ({installation},'Conditions source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES ({source},'capture-v1','{{}}'::jsonb)"
    )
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
                    starts_at: "2026-12-01T00:00:00Z".parse()?,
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
    let mut stage = json!({"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"});
    if let Some(hours) = hours {
        stage["rules"] = json!([{"metric":"temperature","mode":"continuous","permitted_below":"0","permitted_above":"0","duration_hours":hours,"window_hours":null},
            {"metric":"humidity","mode":"continuous","permitted_below":"0","permitted_above":"0","duration_hours":hours,"window_hours":null}]);
    }
    let response = app
        .post(format!("/api/plans/{}/versions", plan.id))
        .token(&token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"title":"Conditions","reason":"Test","steps":[stage]
        }))
        .await;
    response.assert_ok();
    if hours.is_none() {
        response.assert_json_path("steps.0.rules.0.duration_hours", "8");
    }
    let version = response.json()["id"].as_i64().unwrap();
    for target in [chamber, other] {
        chamber_plans::publish(
            target,
            actor,
            &chamber_plans::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Assigned".into(),
                intervals: vec![chamber_plans::Interval {
                    plan_version_id: version,
                    starts_on: "2026-12-01".parse()?,
                    ends_on: None,
                }],
            },
        )
        .await?;
    }
    let received = production::receive(
        actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "LOT-CONDITIONS".into(),
            created_on: "2026-12-01".parse()?,
            unit: "pieces".into(),
            quantity: "10".into(),
            chamber_id: chamber,
            occurred_on: "2026-12-08".parse()?,
            reason: "Received".into(),
        },
    )
    .await?;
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

fn report(metric: &str, key: &str, value: &str, at: Timestamp) -> Value {
    json!({"entity_key":format!("sensor.{metric}"),"namespace":"ha-report-v1","event_key":key,"state":value,
        "unit":if metric == "temperature" { "°C" } else { "%" },"timestamp":at})
}

async fn readings(s: &Setup, temperature: Option<&str>) -> laravel::Result<()> {
    let start: Timestamp = "2026-12-07T23:00:00Z".parse()?;
    let mut data = Vec::new();
    for hour in 0..12 {
        let at = start.checked_add(hour.hours())?;
        data.push(report("humidity", &format!("humidity-{hour}"), "70", at));
        if let Some(value) = temperature {
            data.push(report("temperature", &format!("temperature-{hour}"), value, at));
        }
    }
    receive(s, data).await
}

async fn receive(s: &Setup, data: Vec<Value>) -> laravel::Result<()> {
    ingestion::receive(s.source,&serde_json::to_vec(&json!({"protocol_version":"1","batch_key":str::uuid(),"epoch_key":"capture-v1","lane":"history","items":data}))?).await?;
    let now = laravel::now();
    db::query!("UPDATE ingestion_work w SET available_at = {now} FROM ingestion_batches b WHERE b.id = w.batch_id AND b.source_id = {s.source} AND w.state = 'pending'").update().await?;
    ingestion_processing::run(100).await?;
    Ok(())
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
async fn five_minute_compaction_preserves_prior_incidents_and_references_new_means(
    app: Application,
) -> laravel::Result<()> {
    use app::actions::reading_compaction;
    let s = setup(&app, None).await?;
    readings(&s, Some("12")).await?;
    process().await?;
    let old_incident = temperature_incident(&s).await?;
    let old_run_id = old_incident["deviation_run_id"].as_i64().unwrap();
    let old_run = detector::show(old_run_id).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::begin(s.source).await?;
    while reading_compaction::aggregate_chunk(s.source, 3).await? {}
    reading_compaction::prepare_pruning(s.source).await?;
    while reading_compaction::prune_chunk(s.source, 3).await? {}
    reading_compaction::finish_pruning(s.source).await?;
    assert_eq!(detector::show(old_run_id).await?, old_run);
    assert_eq!(
        db::query!("SELECT count(*) FROM reading_variants WHERE source_id={s.source}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert!(
        db::query!(
            "SELECT EXISTS(SELECT 1 FROM deviation_run_references WHERE run_id={old_run_id}
        AND compacted_evidence->>'variant_id' IS NOT NULL)"
        )
        .scalar::<bool>()
        .await?
        .unwrap()
    );
    db::query!("SET CONSTRAINTS ALL DEFERRED").statement().await?;
    process().await?;
    let summaries = db::query!("SELECT count(*) FROM deviation_run_references WHERE summary_id IS NOT NULL")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(summaries > 0);
    let policy =
        db::query!("SELECT policy_version FROM deviation_runs WHERE chamber_id={s.chamber} ORDER BY id DESC LIMIT 1")
            .scalar::<String>()
            .await?;
    assert_eq!(policy.as_deref(), Some("natural-plan-five-minute-means-v5"));
    assert_eq!(detector::show(old_run_id).await?, old_run);
    Ok(())
}

#[laravel::test]
async fn operational_observation_corrections_retract_exposure_with_exact_version_references(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    let (_, token) = api_tokens::issue(s.actor, "Evidence review", true, false, false, 30).await?;
    readings(&s, Some("12")).await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    let incident_id = incident["id"].as_i64().unwrap();
    let old_run_id = incident["deviation_run_id"].as_i64().unwrap();
    let old_run = detector::show(old_run_id).await?;
    incidents::manage(incident_id, s.actor, str::uuid(), None, "closed", Some(Some(s.actor))).await?;
    incidents::action(
        incident_id,
        s.actor,
        str::uuid(),
        None,
        None,
        "Se conserva la investigación original.",
    )
    .await?;
    app.travel(1.minutes());
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    let variants = db::query!("SELECT jsonb_build_object('id',v.id,'observed_at',v.observed_at) FROM reading_variants v JOIN readings r ON r.id = v.reading_id
        WHERE r.sensor_id = {s.temperature} ORDER BY v.id").select_as::<Value>().await?;
    let mut observation_ids = Vec::new();
    for variant in variants {
        let response = app.post(format!("/api/reading-variants/{}/observations",variant["id"])).token(&token).json(json!({
            "command_id":str::uuid(),"expected_revision":1,"reason":"Correct documented scale interpretation",
            "interpretation":{"value_status":"numeric","numeric_value":"6","unit":"°C","observed_at":variant["observed_at"],
                "parse_error":null,"quality":"recorded","excluded":false}
        })).await;
        response.assert_ok();
        observation_ids.push(response.json()["id"].as_i64().unwrap());
    }
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    process().await?;
    let run = db::query!("SELECT id FROM deviation_runs WHERE chamber_id = {s.chamber} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    for id in observation_ids {
        app.assert_database_has("deviation_run_references", json!({"run_id":run,"observation_id":id}))
            .await;
    }
    let retracted = incidents::show(incident_id).await?;
    assert_eq!(retracted["data"]["fact_status"], "superseded");
    assert_eq!(retracted["data"]["status"], "closed");
    assert_eq!(
        incidents::actions(incident_id, None, 50).await?["data"][0]["description"],
        "Se conserva la investigación original."
    );
    assert_eq!(detector::show(old_run_id).await?, old_run);
    Ok(())
}

#[laravel::test]
async fn identity_resolution_recalculates_exposure_and_revocation_keeps_all_prior_evidence(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, Some("1")).await?;
    let (_, token) = api_tokens::issue(s.actor, "Identity review", true, false, false, 30).await?;
    readings(&s, Some("6")).await?;
    let mut recovered = report("temperature", "recorder-copy", "12", "2026-12-07T23:00:00Z".parse()?);
    recovered["namespace"] = json!("ha-recorder-v1");
    receive(&s, vec![recovered]).await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    let incident_id = incident["id"].as_i64().unwrap();
    let old_run_id = incident["deviation_run_id"].as_i64().unwrap();
    let old_run = detector::show(old_run_id).await?;
    incidents::action(
        incident_id,
        s.actor,
        str::uuid(),
        None,
        None,
        "Contraste de las dos vías de captura.",
    )
    .await?;
    let original =
        db::query!("SELECT id FROM readings WHERE sensor_id = {s.temperature} AND source_event_key = 'temperature-0'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let duplicate =
        db::query!("SELECT id FROM readings WHERE sensor_id = {s.temperature} AND source_event_key = 'recorder-copy'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.travel(1.minutes());
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    let path = format!("/api/sensors/{}/identity-resolutions", s.temperature);
    let mut input = json!({"command_id":str::uuid(),"left_reading_id":original.min(duplicate),"right_reading_id":original.max(duplicate),
        "expected_revision":0,"expected_left_variant_count":1,"expected_right_variant_count":1,
        "decision":"equivalent","canonical_reading_id":original,"reason":"Resolve duplicated delivery","evidence":"Original event matched in the capture journal"});
    let response = app.post(&path).token(&token).json(input.clone()).await;
    response.assert_ok();
    let resolution = response.json()["id"].as_i64().unwrap();
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    process().await?;
    assert_eq!(incidents::show(incident_id).await?["data"]["fact_status"], "superseded");
    let run = db::query!("SELECT id FROM deviation_runs WHERE chamber_id = {s.chamber} ORDER BY id DESC LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.assert_database_has(
        "deviation_run_references",
        json!({"run_id":run,"identity_resolution_id":resolution}),
    )
    .await;
    let resolved_run = detector::show(run).await?;
    input["command_id"] = json!(str::uuid());
    input["expected_revision"] = json!(1);
    input["decision"] = json!("revoked");
    input["canonical_reading_id"] = Value::Null;
    let revoked = app.post(&path).token(&token).json(input).await;
    revoked.assert_ok();
    process().await?;
    let renewed = temperature_incident(&s).await?;
    let renewed_run = renewed["deviation_run_id"].as_i64().unwrap();
    app.assert_database_has(
        "deviation_run_references",
        json!({"run_id":renewed_run,"identity_resolution_id":revoked.json()["id"]}),
    )
    .await;
    assert_eq!(
        incidents::actions(incident_id, None, 50).await?["data"][0]["description"],
        "Contraste de las dos vías de captura."
    );
    assert_eq!(detector::show(old_run_id).await?, old_run);
    assert_eq!(detector::show(run).await?, resolved_run);
    use app::actions::reading_compaction;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    reading_compaction::begin(s.source).await?;
    while reading_compaction::aggregate_chunk(s.source, 100).await? {}
    reading_compaction::prepare_pruning(s.source).await?;
    while reading_compaction::prune_chunk(s.source, 3).await? {}
    reading_compaction::finish_pruning(s.source).await?;
    app.assert_database_count("readings", 0).await;
    app.assert_database_has(
        "deviation_run_references",
        json!({"run_id":run,"compacted_evidence":{"identity_resolution_id":resolution}}),
    )
    .await;
    assert_eq!(detector::show(run).await?, resolved_run);
    Ok(())
}

#[laravel::test]
async fn missing_readings_create_an_attributed_incident_and_sealed_evidence_after_eight_hours(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    readings(&s, None).await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "active");
    assert_eq!(incident["deviation"]["threshold_at"], "2026-12-08T07:00:00+00:00");
    assert_eq!(incident["deviation"]["details"]["measured_microseconds"], 0);
    assert_eq!(
        incident["deviation"]["details"]["assumed_microseconds"],
        43_200_000_000_i64
    );
    assert_eq!(incident["lots"][0]["id"], s.lot);
    app.assert_database_count("incidents", 1).await;
    let run = incident["deviation_run_id"].as_i64().unwrap();
    app.get(format!("/api/chambers/{}/deviation-runs?limit=1", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", run)
        .assert_json_path("processing.pending_input_changes", false);
    app.get(format!("/api/deviation-runs/{run}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("policy_version", "natural-plan-known-history-v4");
    app.get(format!("/api/deviation-runs/{run}"))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    let evidence = detector::show(run).await?;
    let scope = incident["scope_key"].as_str().unwrap();
    assert_eq!(
        evidence["content"]["context"]["streams"][scope]["intervals"][0]["portions"][0]["id"],
        s.portion
    );
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE deviation_runs SET content = '{{}}'::jsonb WHERE id = {run}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
    let extend: laravel::Result<()> = db::transaction(async |_| {
        db::query!("INSERT INTO deviation_run_references(run_id,ordinal,portion_id) VALUES ({run},999999,{s.portion})")
            .insert()
            .await?;
        Ok(())
    })
    .await;
    assert!(extend.is_err());
    process().await?;
    app.assert_database_count("deviation_runs", 1).await;
    app.assert_database_count("incident_revisions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn the_deadline_fires_during_silence_without_another_report(app: Application) -> laravel::Result<()> {
    setup(&app, None).await?;
    app.travel_to("2026-12-08T06:59:59Z".parse::<Timestamp>()?);
    process().await?;
    app.assert_database_count("incidents", 0).await;
    app.travel_to("2026-12-08T07:01:00Z".parse::<Timestamp>()?);
    process().await?;
    app.assert_database_count("incidents", 2).await;
    Ok(())
}

#[laravel::test]
async fn recovery_keeps_the_same_incident_and_preserves_closed_management_and_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, Some("2")).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let first = temperature_incident(&s).await?;
    let id = first["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), None, "closed", Some(Some(s.actor))).await?;
    incidents::action(id, s.actor, str::uuid(), None, None, "Se revisó el lote.").await?;
    app.travel_to("2026-12-08T11:30:00Z".parse::<Timestamp>()?);
    receive(
        &s,
        vec![
            report("temperature", "recovered", "8", "2026-12-08T11:00:00Z".parse()?),
            report("humidity", "more", "70", "2026-12-08T11:00:00Z".parse()?),
        ],
    )
    .await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["id"], id);
    assert_eq!(incident["status"], "closed");
    assert_eq!(incident["fact_status"], "ended");
    assert_eq!(incident["responsible_actor_id"], s.actor);
    assert_eq!(
        incidents::actions(id, None, 50).await?["data"][0]["description"],
        "Se revisó el lote."
    );
    assert_eq!(incident["deviation"]["ends_at"], "2026-12-08T11:00:00+00:00");
    Ok(())
}

#[laravel::test]
async fn late_good_data_retracts_a_false_incident_without_erasing_its_history(app: Application) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    readings(&s, None).await?;
    process().await?;
    let original = temperature_incident(&s).await?;
    readings(&s, Some("6")).await?;
    process().await?;
    let id = original["id"].as_i64().unwrap();
    let revised = incidents::show(id).await?;
    assert_eq!(revised["data"]["fact_status"], "superseded");
    let history = incidents::history(id, None, 50).await?;
    assert_eq!(history["data"][1]["fact_status"], "active");
    app.assert_database_count("incidents", 1).await;
    assert!(detector::show(original["deviation_run_id"].as_i64().unwrap()).await?["sealed_at"].is_string());
    Ok(())
}

async fn correct_temperature(s: &Setup, key: &str, value: &str, change: &str) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!("INSERT INTO observation_versions(source_id,reading_id,variant_id,revision,previous_id,change_key,actor_id,recorded_at,
        reason,normalizer_version,value_status,numeric_value,unit,observed_at,parse_error)
        SELECT o.source_id,o.reading_id,o.variant_id,o.revision+1,o.id,{change},{s.actor},{now},'Correct value',o.normalizer_version,
            'numeric',{value}::numeric,o.unit,o.observed_at,NULL
        FROM readings r JOIN LATERAL (SELECT * FROM observation_versions WHERE reading_id = r.id ORDER BY revision DESC LIMIT 1) o ON true
        WHERE r.sensor_id = {s.temperature} AND r.source_event_key = {key}").insert().await?;
    Ok(())
}

#[laravel::test]
async fn corrected_data_can_split_and_merge_incidents_without_moving_human_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, Some("2")).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?["id"].as_i64().unwrap();
    incidents::action(
        original,
        s.actor,
        str::uuid(),
        None,
        None,
        "Actuación sobre el hecho original.",
    )
    .await?;
    correct_temperature(&s, "temperature-5", "6", "good-correction").await?;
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
    correct_temperature(&s, "temperature-5", "9", "bad-correction").await?;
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
    let s = setup(&app, None).await?;
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    readings(&s, Some("6")).await?;
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    app.assert_database_count("deviation_runs", 0).await;
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    app.travel_to("2026-12-08T11:06:00Z".parse::<Timestamp>()?);
    let replacement = detector::claim().await?.unwrap();
    assert!(replacement.lease_token > claim.lease_token);
    assert_eq!(
        detector::publish(&claim, &prepared).await?,
        detector::Outcome::LostLease
    );
    app.assert_database_count("deviation_runs", 0).await;
    let prepared = detector::prepare(&replacement).await?;
    assert_eq!(
        detector::publish(&replacement, &prepared).await?,
        detector::Outcome::Completed
    );
    Ok(())
}

#[laravel::test]
async fn movement_corrections_recalculate_both_chambers_and_finalization_ends_exposure(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, Some("2")).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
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
    let correction = movement_revisions::publish(
        moved["operation_id"].as_i64().unwrap(),
        s.actor,
        &movement_revisions::Correction {
            reviewed_changes: None,
            expected_route_revision: None,
            descendants: vec![],
            command_id: str::uuid(),
            expected_revision: 0,
            status: "cancelled".into(),
            destination_id: None,
            quantity: None,
            occurred_on: "2026-12-09".parse()?,
            reason: "Incorrect movement".into(),
            reference_choices: vec![],
        },
    )
    .await?;
    process().await?;
    let withdrawn = incidents::show(destination).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    let recalculation = detector::show(withdrawn["data"]["recalculation_run_id"].as_i64().unwrap()).await?;
    assert!(
        recalculation["content"]["context"]["authority"]["movement_revision_ids"]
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
    let s = setup(&app, Some("2")).await?;
    app.travel_to("2026-12-11T12:00:00Z".parse::<Timestamp>()?);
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
    let run_id = before["data"]["deviation_run_id"].as_i64().unwrap();
    let original_run = detector::show(run_id).await?;
    incidents::action(
        destination,
        s.actor,
        str::uuid(),
        None,
        None,
        "Revisión anterior del recorrido.",
    )
    .await?;
    let route = app.get(format!("/api/lots/{}/route", s.lot)).token(&s.token).await;
    route.assert_ok();
    let path = format!("/api/movements/{}/revisions", moved["operation_id"]);
    let mut input = json!({
        "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],
        "status":"corrected","destination_id":s.other,"quantity":"10","occurred_on":"2026-12-10","reason":"Correct arrival day"
    });
    let preview = app.post(&path).token(&s.token).json(input.clone()).await;
    preview.assert_ok().assert_json_path("review_required", true);
    input["reviewed_changes"] = preview.json()["changes"].clone();
    let response = app.post(&path).token(&s.token).json(input).await;
    response.assert_ok();
    process().await?;
    let withdrawn = incidents::show(destination).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    assert_eq!(
        incidents::actions(destination, None, 50).await?["data"][0]["description"],
        "Revisión anterior del recorrido."
    );
    assert_eq!(detector::show(run_id).await?, original_run);
    let updated = incidents::show(source_id).await?;
    assert_eq!(updated["data"]["deviation"]["ends_at"], "2026-12-09T23:00:00+00:00");
    let new_run = detector::show(updated["data"]["deviation_run_id"].as_i64().unwrap()).await?;
    for revision in response.json()["replayed_movements"].as_array().unwrap() {
        assert!(
            new_run["content"]["context"]["authority"]["movement_revision_ids"]
                .as_array()
                .unwrap()
                .contains(&revision["revision_id"])
        );
    }
    Ok(())
}

async fn replace_plan(s: &Setup, steps: Value) -> laravel::Result<()> {
    let plan = db::query!("SELECT id FROM plans WHERE code = 'conditions'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let version = plans::publish(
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
    .await?;
    chamber_plans::publish(
        s.chamber,
        s.actor,
        &chamber_plans::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Updated calendar".into(),
            intervals: vec![chamber_plans::Interval {
                plan_version_id: version,
                starts_on: "2026-12-01".parse()?,
                ends_on: None,
            }],
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn origin_corrections_invalidate_stale_calculations_and_pin_lot_versions_without_erasing_actions(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":10,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"},
        {"name":"Older","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80"}
    ])).await?;
    readings(&s, Some("6")).await?;
    process().await?;
    app.assert_database_count("incidents", 0).await;
    let original_id =
        db::query!("SELECT id FROM deviation_runs WHERE chamber_id = {s.chamber} ORDER BY id DESC LIMIT 1")
            .scalar::<i64>()
            .await?
            .unwrap();
    let original_run = detector::show(original_id).await?;
    app.travel(1.minutes());
    let claim = detector::claim().await?.unwrap();
    let prepared = detector::prepare(&claim).await?;
    let route = app.get(format!("/api/lots/{}/route", s.lot)).token(&s.token).await;
    route.assert_ok();
    let response = app
        .post(format!("/api/lots/{}/revisions", s.lot))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],
            "code":"CORRECTED-LOT","created_on":"2026-11-20","reason":"Correct origin date"
        }))
        .await;
    response.assert_ok();
    let correction = response.json();
    assert_eq!(detector::publish(&claim, &prepared).await?, detector::Outcome::Stale);
    process().await?;
    let detected = temperature_incident(&s).await?;
    let id = detected["id"].as_i64().unwrap();
    let run_id = detected["deviation_run_id"].as_i64().unwrap();
    let run = detector::show(run_id).await?;
    assert!(
        run["content"]["context"]["authority"]["lot_revision_ids"]
            .as_array()
            .unwrap()
            .contains(&correction["revision_id"])
    );
    let revision_id = correction["revision_id"].as_i64().unwrap();
    app.assert_database_has(
        "deviation_run_references",
        json!({"run_id":run_id,"lot_revision_id":revision_id}),
    )
    .await;
    let streams = run["content"]["context"]["streams"].as_object().unwrap();
    let portion = &streams.values().next().unwrap()["intervals"][0]["portions"][0];
    assert_eq!(portion["created_on"], "2026-11-20");
    assert_eq!(portion["lot_code"], "CORRECTED-LOT");
    assert_eq!(portion["lot_revision_id"], revision_id);
    incidents::manage(id, s.actor, str::uuid(), None, "closed", Some(Some(s.actor))).await?;
    incidents::action(
        id,
        s.actor,
        str::uuid(),
        None,
        None,
        "Se revisó la documentación de origen.",
    )
    .await?;
    app.post(format!("/api/lots/{}/revisions", s.lot))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":1,"expected_route_revision":correction["route_revision"],
            "code":"LOT-CONDITIONS","created_on":"2026-12-01","reason":"Restore documented origin"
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
    assert_eq!(detector::show(run_id).await?, run);
    assert_eq!(detector::show(original_id).await?, original_run);
    Ok(())
}

#[laravel::test]
async fn corrected_origin_recalculates_finished_lot_exposure_in_former_chambers(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":10,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"},
        {"name":"Older","duration_days":null,"temperature_min":"20","temperature_max":"25","humidity_min":"60","humidity_max":"80"}
    ])).await?;
    app.travel_to("2026-12-09T12:00:00Z".parse::<Timestamp>()?);
    let start: Timestamp = "2026-12-07T23:00:00Z".parse()?;
    let mut reports = Vec::new();
    for hour in 0..24 {
        let at = start.checked_add(hour.hours())?;
        reports.push(report("temperature", &format!("temp-{hour}"), "6", at));
        reports.push(report("humidity", &format!("hum-{hour}"), "70", at));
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
    app.post(format!("/api/lots/{}/revisions", s.lot))
        .token(&s.token)
        .json(json!({
            "command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route.json()["route_revision"],
            "code":"FINISHED-CORRECTED","created_on":"2026-11-20","reason":"Origin correction after completion"
        }))
        .await
        .assert_ok();
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["fact_status"], "ended");
    assert_eq!(incident["deviation"]["starts_at"], "2026-12-07T23:00:00+00:00");
    assert_eq!(incident["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    assert_eq!(incident["lots"][0]["code"], "FINISHED-CORRECTED");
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
    let s = setup(&app, None).await?;
    replace_plan(&s,json!([{"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80",
        "rules":[{"metric":"temperature","mode":"cumulative","permitted_below":"0","permitted_above":"0","duration_hours":"2","window_hours":"4"},
            {"metric":"humidity","mode":"continuous","permitted_below":"0","permitted_above":"0","duration_hours":"8","window_hours":null}]}])).await?;
    readings(&s, Some("6")).await?;
    correct_temperature(&s, "temperature-0", "9", "first-bad-hour").await?;
    correct_temperature(&s, "temperature-2", "9", "second-bad-hour").await?;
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
    let s = setup(&app, None).await?;
    replace_plan(&s,json!([
        {"name":"Young","duration_days":5,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"},
        {"name":"Older","duration_days":null,"temperature_min":"10","temperature_max":"14","humidity_min":"60","humidity_max":"80"}
    ])).await?;
    let young = production::receive(
        s.actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "YOUNG".into(),
            created_on: "2026-12-08".parse()?,
            unit: "pieces".into(),
            quantity: "5".into(),
            chamber_id: s.chamber,
            occurred_on: "2026-12-08".parse()?,
            reason: "Young arrival".into(),
        },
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
    let s = setup(&app, None).await?;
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
                starts_at: "2026-12-01T00:00:00Z".parse()?,
                ends_at: None,
                position: 2,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installation".into(),
            }],
        },
    )
    .await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    assert_eq!(incident["deviation"]["details"]["measured_microseconds"], 0);
    assert_eq!(
        incident["deviation"]["details"]["assumed_microseconds"],
        43_200_000_000_i64
    );
    let run = detector::show(incident["deviation_run_id"].as_i64().unwrap()).await?;
    let scope = incident["scope_key"].as_str().unwrap();
    assert_eq!(
        run["content"]["context"]["streams"][scope]["intervals"][0]["samples"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    Ok(())
}

#[laravel::test]
async fn fixed_sensor_windows_cover_the_stay_before_the_mapping_was_registered(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, Some("0.25")).await?;
    readings(&s, Some("12")).await?;
    app::actions::reading_compaction::begin(s.source).await?;
    while app::actions::reading_compaction::aggregate_chunk(s.source, 100).await? {}
    sensor_mappings::publish(
        s.temperature,
        s.actor,
        &sensor_mappings::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Correct installation time".into(),
            intervals: vec![sensor_mappings::Interval {
                chamber_id: s.chamber,
                starts_at: "2026-12-08T10:15:00Z".parse()?,
                ends_at: None,
                position: 1,
                certainty: sensor_mappings::Certainty::Confirmed,
                evidence_note: "Installed at 10:15".into(),
            }],
        },
    )
    .await?;
    process().await?;
    let incident = temperature_incident(&s).await?;
    let run = detector::show(incident["deviation_run_id"].as_i64().unwrap()).await?;
    let scope = incident["scope_key"].as_str().unwrap();
    let intervals = run["content"]["context"]["streams"][scope]["intervals"]
        .as_array()
        .unwrap();
    assert_eq!(intervals[0]["state"], "measured_outside");
    let sample = &intervals[0]["samples"][0];
    assert!(sample["missing_reason"].is_null());
    assert_eq!(sample["sensor_id"], s.temperature);
    assert_eq!(sample["observation"]["summary"]["sample_count"], 1);
    Ok(())
}

#[laravel::test]
async fn natural_stage_changes_end_the_previous_rule_at_madrid_midnight_and_restart_its_successor(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    replace_plan(&s,json!([
        {"name":"First","duration_days":8,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"},
        {"name":"Final","duration_days":null,"temperature_min":"4","temperature_max":"8","humidity_min":"60","humidity_max":"80"}
    ])).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?["id"].as_i64().unwrap();
    app.travel_to("2026-12-08T23:00:00Z".parse::<Timestamp>()?);
    process().await?;
    let ended = incidents::show(original).await?;
    assert_eq!(ended["data"]["fact_status"], "ended");
    assert_eq!(ended["data"]["deviation"]["ends_at"], "2026-12-08T23:00:00+00:00");
    app.travel_to("2026-12-09T08:00:00Z".parse::<Timestamp>()?);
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
    let s = setup(&app, None).await?;
    readings(&s, Some("6")).await?;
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
    let incident = temperature_incident(&s).await?;
    let calculation = detector::show(incident["deviation_run_id"].as_i64().unwrap()).await?;
    assert!(
        calculation["content"]["context"]["authority"]["mapping_revision_ids"]
            .as_array()
            .unwrap()
            .contains(&json!(mapping))
    );
    let calendar = chamber_plans::publish(
        s.chamber,
        s.actor,
        &chamber_plans::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Withdraw mistaken plan".into(),
            intervals: vec![],
        },
    )
    .await?;
    process().await?;
    let withdrawn = incidents::show(incident["id"].as_i64().unwrap()).await?;
    assert_eq!(withdrawn["data"]["fact_status"], "superseded");
    let calculation = detector::show(withdrawn["data"]["recalculation_run_id"].as_i64().unwrap()).await?;
    assert_eq!(
        calculation["content"]["context"]["authority"]["plan_revision_id"],
        calendar
    );
    assert_eq!(calculation["content"]["context"]["unassigned"][0]["reason"], "no_plan");
    Ok(())
}

#[laravel::test]
async fn retrospective_reappearances_link_previous_evidence_and_closed_incidents_flag_new_facts(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app, None).await?;
    readings(&s, Some("9")).await?;
    process().await?;
    let original = temperature_incident(&s).await?;
    let id = original["id"].as_i64().unwrap();
    incidents::manage(id, s.actor, str::uuid(), None, "closed", None).await?;
    assert_eq!(incidents::show(id).await?["data"]["new_evidence_since_closure"], false);
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    process().await?;
    let updated = incidents::show(id).await?;
    assert_eq!(updated["data"]["status"], "closed");
    assert_eq!(updated["data"]["new_evidence_since_closure"], true);
    let version = chamber_plans::resolve_at(s.chamber, None, laravel::now().timestamp())
        .await?
        .plan_version_id
        .unwrap();
    chamber_plans::publish(
        s.chamber,
        s.actor,
        &chamber_plans::Revision {
            command_id: str::uuid(),
            expected_revision: 1,
            reason: "Withdraw mistaken attribution".into(),
            intervals: vec![],
        },
    )
    .await?;
    process().await?;
    assert_eq!(incidents::show(id).await?["data"]["fact_status"], "superseded");
    chamber_plans::publish(
        s.chamber,
        s.actor,
        &chamber_plans::Revision {
            command_id: str::uuid(),
            expected_revision: 2,
            reason: "Restore verified attribution".into(),
            intervals: vec![chamber_plans::Interval {
                plan_version_id: version,
                starts_on: "2026-12-01".parse()?,
                ends_on: None,
            }],
        },
    )
    .await?;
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
