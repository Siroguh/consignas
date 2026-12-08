use app::actions::{api_tokens, ingestion, ingestion_processing};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

struct Setup {
    source: i64,
    sensor: i64,
    actor: i64,
    token: String,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let installation = str::uuid();
    let source =
        db::query!("INSERT INTO sources(installation_key,name) VALUES ({installation},'Evidence source') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap();
    let sensor = db::query!("INSERT INTO sensors(source_id,entity_key,metric,name) VALUES ({source},'sensor.review','temperature','Review') RETURNING id").insert_returning_id().await?.unwrap();
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES ({source},'capture-v1','{{}}'::jsonb)"
    )
    .insert()
    .await?;
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Evidence operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Evidence", true, false, false, 30).await?;
    Ok(Setup {
        source,
        sensor,
        actor,
        token,
    })
}

fn report(key: &str, value: &str, at: &str) -> Value {
    json!({"entity_key":"sensor.review","namespace":"ha-report-v1","event_key":key,"state":value,"unit":"°C","timestamp":at})
}

async fn receive(s: &Setup, reports: Vec<Value>) -> laravel::Result<Value> {
    let receipt = ingestion::receive(s.source,&serde_json::to_vec(&json!({"protocol_version":"1","batch_key":str::uuid(),"epoch_key":"capture-v1","lane":"live","items":reports}))?).await?;
    let now = laravel::now();
    db::query!("UPDATE ingestion_work w SET available_at = {now} FROM ingestion_batches b WHERE b.id = w.batch_id AND b.source_id = {s.source} AND w.state = 'pending'").update().await?;
    ingestion_processing::run(100).await?;
    Ok(receipt.body)
}

fn correction(revision: i32, value: &str, at: Option<&str>) -> Value {
    json!({"command_id":str::uuid(),"expected_revision":revision,"reason":"Documented correction",
        "interpretation":{"value_status":"numeric","numeric_value":value,"unit":"°C","observed_at":at,"parse_error":null,"quality":"recorded","excluded":false}})
}

async fn coverage(app: &Application, s: &Setup) -> Value {
    let response = app
        .get(format!(
            "/api/sensors/{}/coverage?from=2026-12-08T09:00:00Z&to=2026-12-08T11:00:00Z",
            s.sensor
        ))
        .token(&s.token)
        .await;
    response.assert_ok();
    response.json()
}

fn resolution(left: i64, right: i64, canonical: i64) -> Value {
    json!({"command_id":str::uuid(),"left_reading_id":left.min(right),"right_reading_id":left.max(right),"expected_revision":0,
        "expected_left_variant_count":1,"expected_right_variant_count":1,"decision":"equivalent","canonical_reading_id":canonical,
        "reason":"Reconcile delivery paths","evidence":"Capture log links the two transport identities to one physical report"})
}

#[laravel::test]
async fn observation_corrections_preserve_original_bytes_and_versions_and_survive_reprocessing(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let raw = report("one", "5", "2026-12-08T09:00:00Z");
    let receipt = receive(&s, vec![raw.clone()]).await?;
    let variant = receipt["items"][0]["variant_id"].as_i64().unwrap();
    let before = db::query!("SELECT to_jsonb(v) FROM reading_variants v WHERE id = {variant}")
        .scalar::<Value>()
        .await?
        .unwrap();
    let path = format!("/api/reading-variants/{variant}/observations");
    let initial = app.get(format!("{path}/1")).token(&s.token).await;
    initial.assert_ok().assert_json_path("numeric_value", "5");
    let input = correction(1, "6.123456789012345678901234567890", Some("2026-12-08T10:00:00Z"));
    let updated = app.post(&path).token(&s.token).json(input.clone()).await;
    updated
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("actor_id", s.actor)
        .assert_json_path("numeric_value", "6.123456789012345678901234567890");
    app.post(&path)
        .token(&s.token)
        .json(correction(2, "7", None))
        .await
        .assert_ok();
    assert_eq!(
        app.post(&path).token(&s.token).json(input.clone()).await.json(),
        updated.json()
    );
    let mut conflicting = input;
    conflicting["interpretation"]["numeric_value"] = json!("8");
    app.post(&path)
        .token(&s.token)
        .json(conflicting)
        .await
        .assert_status(409);
    receive(&s, vec![raw]).await?;
    app.assert_database_count("observation_versions", 3).await;
    assert_eq!(
        app.get(format!("{path}/1")).token(&s.token).await.json(),
        initial.json()
    );
    assert_eq!(
        db::query!("SELECT to_jsonb(v) FROM reading_variants v WHERE id = {variant}")
            .scalar::<Value>()
            .await?
            .unwrap(),
        before
    );
    app.get(format!("{path}?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 3)
        .assert_json_path("next_before", 3);
    app.get(format!("{path}?limit=1&before=3"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 2);
    app.get(format!("{path}/99")).token(&s.token).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn observation_review_rejects_unauthorized_stale_and_incoherent_interpretations(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(&s, vec![report("one", "5", "2026-12-08T09:00:00Z")]).await?;
    let path = format!(
        "/api/reading-variants/{}/observations",
        receipt["items"][0]["variant_id"]
    );
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 30).await?;
    let input = correction(1, "6", Some("2026-12-08T09:00:00Z"));
    app.get(&path).await.assert_status(401);
    app.get(format!("{path}/1")).await.assert_status(401);
    app.post(&path).json(input.clone()).await.assert_status(401);
    app.post(&path)
        .token(&read)
        .json(input.clone())
        .await
        .assert_status(403);
    app.get(&path).token(&read).await.assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(correction(2, "6", None))
        .await
        .assert_status(409);
    for (field, value) in [
        ("numeric_value", Value::Null),
        ("numeric_value", json!("NaN")),
        ("numeric_value", json!("Infinity")),
        ("value_status", json!("unknown")),
        ("value_status", json!("invalid")),
        ("quality", json!("approved")),
        ("parse_error", json!("Error")),
        ("observed_at", json!("2026-12-08T09:00:00.0000001Z")),
        ("unit", json!("a\0b")),
    ] {
        let mut bad = input.clone();
        bad["interpretation"][field] = value;
        app.post(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    let mut forged = input;
    forged["actor_id"] = json!(s.actor);
    app.post(&path).token(&s.token).json(forged).await.assert_status(422);
    app.assert_database_count("observation_versions", 1).await;
    Ok(())
}

#[laravel::test]
async fn correcting_time_unit_quality_and_exclusion_changes_coverage_without_inventing_reports(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(&s, vec![report("one", "5", "not-a-time")]).await?;
    let path = format!(
        "/api/reading-variants/{}/observations",
        receipt["items"][0]["variant_id"]
    );
    assert_eq!(coverage(&app, &s).await["unplaced_report_count"], 1);
    let mut input = correction(1, "5", Some("2026-12-08T09:00:00Z"));
    input["interpretation"]["unit"] = json!("F");
    app.post(&path).token(&s.token).json(input).await.assert_ok();
    assert_eq!(coverage(&app, &s).await["intervals"][0]["reason"], "unsupported_unit");
    let mut input = correction(2, "5", Some("2026-12-08T09:00:00Z"));
    input["interpretation"]["quality"] = json!("disputed");
    app.post(&path).token(&s.token).json(input).await.assert_ok();
    assert_eq!(
        coverage(&app, &s).await["intervals"][0]["reason"],
        "disputed_observation"
    );
    app.post(&path)
        .token(&s.token)
        .json(correction(3, "5", Some("2026-12-08T10:00:00Z")))
        .await
        .assert_ok();
    let usable = coverage(&app, &s).await;
    assert_eq!(usable["covered_microseconds"], 3_600_000_000_i64);
    assert_eq!(usable["intervals"][0]["reason"], "no_recent_reading");
    let mut excluded = correction(4, "5", None);
    excluded["interpretation"]["excluded"] = json!(true);
    let response = app.post(&path).token(&s.token).json(excluded).await;
    response.assert_ok();
    let result = coverage(&app, &s).await;
    assert_eq!(result["unplaced_report_count"], 0);
    assert_eq!(result["covered_microseconds"], 0);
    assert_eq!(result["retained_evidence"][0]["observation_id"], response.json()["id"]);
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("reading_variants", 1).await;
    Ok(())
}

#[laravel::test]
async fn conflicting_variants_need_explicit_exclusion_and_a_new_variant_reopens_uncertainty(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(
        &s,
        vec![
            report("one", "5", "2026-12-08T09:00:00Z"),
            report("one", "8", "2026-12-08T09:00:00Z"),
        ],
    )
    .await?;
    assert_eq!(coverage(&app, &s).await["intervals"][0]["reason"], "conflicting_report");
    let path = format!(
        "/api/reading-variants/{}/observations",
        receipt["items"][1]["variant_id"]
    );
    let mut input = correction(1, "8", Some("2026-12-08T09:00:00Z"));
    input["interpretation"]["excluded"] = json!(true);
    app.post(&path).token(&s.token).json(input.clone()).await.assert_ok();
    assert_eq!(coverage(&app, &s).await["covered_microseconds"], 3_600_000_000_i64);
    receive(&s, vec![report("one", "9", "2026-12-08T09:00:00Z")]).await?;
    assert_eq!(coverage(&app, &s).await["intervals"][0]["reason"], "conflicting_report");
    input["command_id"] = json!(str::uuid());
    input["expected_revision"] = json!(2);
    input["interpretation"]["excluded"] = json!(false);
    app.post(&path).token(&s.token).json(input).await.assert_ok();
    app.assert_database_count("reading_variants", 3).await;
    Ok(())
}

#[laravel::test]
async fn identity_equivalence_and_revocation_preserve_reports_and_do_not_extend_coverage(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let mut recovered = report("recorder-1", "5", "2026-12-08T09:30:00Z");
    recovered["namespace"] = json!("ha-recorder-v1");
    let receipt = receive(&s, vec![report("live", "5", "2026-12-08T09:00:00Z"), recovered]).await?;
    let (left, right) = (
        receipt["items"][0]["reading_id"].as_i64().unwrap(),
        receipt["items"][1]["reading_id"].as_i64().unwrap(),
    );
    assert_eq!(coverage(&app, &s).await["covered_microseconds"], 5_400_000_000_i64);
    let path = format!("/api/sensors/{}/identity-resolutions", s.sensor);
    let input = resolution(left, right, left);
    let published = app.post(&path).token(&s.token).json(input.clone()).await;
    published
        .assert_ok()
        .assert_json_path("revision", 1)
        .assert_json_path("actor_id", s.actor);
    let id = published.json()["id"].as_i64().unwrap();
    let result = coverage(&app, &s).await;
    assert_eq!(result["covered_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["identity_resolution_ids"], json!([id]));
    assert_eq!(result["retained_evidence"].as_array().unwrap().len(), 2);
    let mut revoked = input.clone();
    revoked["command_id"] = json!(str::uuid());
    revoked["expected_revision"] = json!(1);
    revoked["decision"] = json!("revoked");
    revoked["canonical_reading_id"] = Value::Null;
    app.post(&path)
        .token(&s.token)
        .json(revoked)
        .await
        .assert_ok()
        .assert_json_path("previous_id", id);
    assert_eq!(coverage(&app, &s).await["covered_microseconds"], 5_400_000_000_i64);
    assert_eq!(
        app.post(&path).token(&s.token).json(input).await.json(),
        published.json()
    );
    assert_eq!(
        app.get(format!("/api/report-identity-resolutions/{id}"))
            .token(&s.token)
            .await
            .json(),
        published.json()
    );
    app.get(format!("{path}?limit=1&reading_id={right}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.decision", "revoked")
        .assert_json_path("data.0.applicable", false);
    app.assert_database_count("readings", 2).await;
    app.assert_database_count("reading_variants", 2).await;
    Ok(())
}

#[laravel::test]
async fn new_variant_evidence_suspends_identity_equivalence_until_explicitly_reviewed(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(
        &s,
        vec![
            report("a", "5", "2026-12-08T09:00:00Z"),
            report("b", "7", "2026-12-08T09:00:00Z"),
        ],
    )
    .await?;
    let (left, right) = (
        receipt["items"][0]["reading_id"].as_i64().unwrap(),
        receipt["items"][1]["reading_id"].as_i64().unwrap(),
    );
    let path = format!("/api/sensors/{}/identity-resolutions", s.sensor);
    let mut input = resolution(left, right, left);
    app.post(&path).token(&s.token).json(input.clone()).await.assert_ok();
    assert_eq!(coverage(&app, &s).await["intervals"][0]["numeric_value"], "5");
    let extra = receive(&s, vec![report("b", "8", "2026-12-07T09:00:00Z")]).await?;
    let retained = coverage(&app, &s).await;
    assert!(
        retained["retained_evidence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["variant_id"] == extra["items"][0]["variant_id"])
    );
    assert_eq!(coverage(&app, &s).await["intervals"][0]["reason"], "conflicting_report");
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.is_current", true)
        .assert_json_path("data.0.applicable", false);
    input["command_id"] = json!(str::uuid());
    input["expected_revision"] = json!(1);
    app.post(&path)
        .token(&s.token)
        .json(input.clone())
        .await
        .assert_status(409);
    input["expected_right_variant_count"] = json!(2);
    app.post(&path).token(&s.token).json(input).await.assert_ok();
    assert_eq!(coverage(&app, &s).await["intervals"][0]["numeric_value"], "5");
    Ok(())
}

#[laravel::test]
async fn identity_resolution_rejects_unauthorized_foreign_stale_and_cyclic_choices(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(
        &s,
        vec![
            report("a", "5", "2026-12-08T09:00:00Z"),
            report("b", "5", "2026-12-08T09:30:00Z"),
            report("c", "5", "2026-12-08T10:00:00Z"),
        ],
    )
    .await?;
    let ids: Vec<_> = receipt["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["reading_id"].as_i64().unwrap())
        .collect();
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let path = format!("/api/sensors/{}/identity-resolutions", s.sensor);
    let (_, read) = api_tokens::issue(s.actor, "Read", false, false, false, 30).await?;
    let input = resolution(a, b, b);
    app.get(&path).await.assert_status(401);
    app.get("/api/report-identity-resolutions/1").await.assert_status(401);
    app.post(&path).json(input.clone()).await.assert_status(401);
    app.post(&path)
        .token(&read)
        .json(input.clone())
        .await
        .assert_status(403);
    for (field, value) in [
        ("left_reading_id", json!(b)),
        ("canonical_reading_id", json!(c)),
        ("evidence", json!("")),
        ("actor_id", json!(s.actor)),
    ] {
        let mut bad = input.clone();
        bad[field] = value;
        app.post(&path).token(&s.token).json(bad).await.assert_status(422);
    }
    let other = setup(&app).await?;
    let foreign = receive(&other, vec![report("foreign", "5", "2026-12-08T09:00:00Z")]).await?;
    let mut bad = input.clone();
    bad["right_reading_id"] = foreign["items"][0]["reading_id"].clone();
    bad["canonical_reading_id"] = json!(a);
    app.post(&path).token(&s.token).json(bad).await.assert_status(422);
    app.post(&path).token(&s.token).json(input.clone()).await.assert_ok();
    let mut stale = input;
    stale["command_id"] = json!(str::uuid());
    app.post(&path).token(&s.token).json(stale).await.assert_status(409);
    app.post(&path)
        .token(&s.token)
        .json(resolution(b, c, c))
        .await
        .assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(resolution(a, c, a))
        .await
        .assert_status(422);
    app.post(&path)
        .token(&s.token)
        .json(resolution(a, c, c))
        .await
        .assert_status(422);
    assert_eq!(coverage(&app, &s).await["intervals"][0]["reason"], "no_recent_reading");
    assert_eq!(
        coverage(&app, &s).await["intervals"][1]["observed_at"],
        "2026-12-08T10:00:00Z"
    );
    app.assert_database_count("report_identity_resolutions", 2).await;
    Ok(())
}

#[laravel::test]
async fn postgres_preserves_review_evidence_and_rejects_cycles_without_the_api(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let receipt = receive(
        &s,
        vec![
            report("a", "5", "2026-12-08T09:00:00Z"),
            report("b", "5", "2026-12-08T09:00:00Z"),
            report("c", "5", "2026-12-08T09:00:00Z"),
        ],
    )
    .await?;
    let ids: Vec<_> = receipt["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["reading_id"].as_i64().unwrap())
        .collect();
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let path = format!("/api/sensors/{}/identity-resolutions", s.sensor);
    app.post(&path)
        .token(&s.token)
        .json(resolution(a, b, b))
        .await
        .assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(resolution(b, c, c))
        .await
        .assert_ok();
    let cycle: laravel::Result<()> = db::transaction(async |_| {
        let command = str::uuid(); let now = laravel::now();
        db::query!("INSERT INTO report_identity_resolutions(sensor_id,left_reading_id,right_reading_id,revision,command_id,command_payload,actor_id,recorded_at,reason,evidence,decision,canonical_reading_id,left_variant_count,right_variant_count)
            VALUES ({s.sensor},{a},{c},1,{command},'{{}}'::jsonb,{s.actor},{now},'Cycle','Evidence','equivalent',{a},1,1)").insert().await?;
        Ok(())
    }).await;
    assert!(cycle.unwrap_err().to_string().contains("acyclic representative"));
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("DELETE FROM report_identity_resolutions WHERE sensor_id = {s.sensor}")
            .delete()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    let variant = receipt["items"][0]["variant_id"].as_i64().unwrap();
    let mutation: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE observation_versions SET excluded = true WHERE variant_id = {variant}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutation.is_err());
    app.assert_database_count("report_identity_resolutions", 2).await;
    Ok(())
}
