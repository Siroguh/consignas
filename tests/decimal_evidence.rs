use app::actions::{api_tokens, ingestion, ingestion_processing, ingestion_sources};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const OVERSIZED: &str = "123456789012345678901234567890e1000";

struct Setup {
    source: i64,
    sensor: i64,
    token: String,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T12:00:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let installation_key = str::uuid().to_string();
    db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ({installation_key}::uuid,'Legacy decimal evidence')"
    )
    .insert()
    .await?;
    let source = ingestion_sources::enroll(&ingestion_sources::Enrollment {
        installation_key,
        name: "Decimal evidence".into(),
        epoch_key: "capture-v1".into(),
        sensors: vec![ingestion_sources::Sensor {
            entity_key: "sensor.decimal".into(),
            name: "Decimal sensor".into(),
            metric: "temperature".into(),
        }],
    })
    .await?;
    let sensor = db::query!("SELECT id FROM sensors WHERE source_id = {source}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Decimal reviewer') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Decimal evidence", true, false, false, 30).await?;
    Ok(Setup { source, sensor, token })
}

async fn receive(s: &Setup, key: &str, state: &str) -> laravel::Result<i64> {
    let receipt = ingestion::receive(
        s.source,
        &serde_json::to_vec(&json!({
            "protocol_version":"1", "batch_key":str::uuid(), "epoch_key":"capture-v1", "lane":"live",
            "items":[{"entity_key":"sensor.decimal", "namespace":"ha-report-v1", "event_key":key,
                "state":state, "unit":"°C", "timestamp":"2026-12-08T10:00:00Z"}]
        }))?,
    )
    .await?;
    let now = laravel::now();
    db::query!(
        "UPDATE ingestion_work w SET available_at = {now} FROM ingestion_batches b
        WHERE b.id = w.batch_id AND b.source_id = {s.source} AND w.state = 'pending'"
    )
    .update()
    .await?;
    assert_eq!(ingestion_processing::run(1).await?, 1);
    Ok(receipt.body["items"][0]["variant_id"].as_i64().unwrap())
}

async fn coverage(app: &Application, s: &Setup) -> Value {
    let response = app
        .get(format!(
            "/api/sensors/{}/coverage?from=2026-12-08T10:00:00Z&to=2026-12-08T11:00:00Z",
            s.sensor
        ))
        .token(&s.token)
        .await;
    response.assert_ok();
    response.json()
}

fn correction(value: &str) -> Value {
    json!({"command_id":str::uuid(), "expected_revision":1, "reason":"Reviewed decimal",
        "interpretation":{"value_status":"numeric", "numeric_value":value, "unit":"°C",
            "observed_at":"2026-12-08T10:00:00Z", "parse_error":null, "quality":"recorded", "excluded":false}})
}

#[laravel::test]
async fn ingestion_retains_non_roundtripping_decimals_as_invalid_evidence(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let raw = format!(" {OVERSIZED} ");
    let variant = receive(&s, "oversized", &raw).await?;
    let result = coverage(&app, &s).await;
    assert_eq!(result["covered_microseconds"], 0);
    assert_eq!(result["intervals"][0]["reason"], "invalid_value");
    assert_eq!(result["intervals"][0]["evidence"][0]["variant_id"], variant);
    app.assert_database_has("reading_variants", json!({"id":variant, "raw_state":raw}))
        .await;
    let observation = app
        .get(format!("/api/reading-variants/{variant}/observations/1"))
        .token(&s.token)
        .await;
    observation
        .assert_ok()
        .assert_json_path("value_status", "invalid")
        .assert_json_path("numeric_value", Value::Null);
    assert!(!observation.json()["parse_error"].as_str().unwrap().is_empty());
    app.assert_database_has("ingestion_work", json!({"state":"completed"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn corrections_reject_decimals_that_postgres_cannot_roundtrip(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let variant = receive(&s, "original", "5").await?;
    let path = format!("/api/reading-variants/{variant}/observations");
    for value in [
        OVERSIZED.to_string(),
        format!("-{OVERSIZED}"),
        format!("0.{}1e-1000", "0".repeat(23)),
    ] {
        app.post(&path)
            .token(&s.token)
            .json(correction(&value))
            .await
            .assert_status(422)
            .assert_invalid(&["interpretation.numeric_value"]);
    }
    app.assert_database_count("observation_versions", 1).await;
    assert_eq!(coverage(&app, &s).await["intervals"][0]["numeric_value"], "5");
    Ok(())
}

#[laravel::test]
async fn historical_oversized_numeric_values_interrupt_coverage_with_evidence(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let variant = receive(&s, "historical", "5").await?;
    let observation = db::query!(
        "INSERT INTO observation_versions
        (source_id,reading_id,variant_id,revision,previous_id,change_key,actor_id,recorded_at,
            reason,normalizer_version,value_status,numeric_value,unit,observed_at)
        SELECT source_id,reading_id,variant_id,2,id,'legacy-decimal',actor_id,recorded_at,
            'Historical interpretation','legacy-v1','numeric',{OVERSIZED}::numeric,unit,observed_at
        FROM observation_versions WHERE variant_id = {variant} AND revision = 1 RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    let stored = db::query!("SELECT numeric_value::text FROM observation_versions WHERE id = {observation}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(stored.len(), 1030);
    let valid = receive(&s, "simultaneous-valid", "5").await?;
    let result = coverage(&app, &s).await;
    assert_eq!(result["covered_microseconds"], 0);
    assert_eq!(result["missing_microseconds"], 3_600_000_000_i64);
    assert_eq!(result["intervals"][0]["reason"], "invalid_value");
    assert!(result["intervals"][0]["numeric_value"].is_null());
    let evidence = result["intervals"][0]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 2);
    assert!(
        evidence
            .iter()
            .any(|e| e["variant_id"] == variant && e["observation_id"] == observation)
    );
    assert!(evidence.iter().any(|e| e["variant_id"] == valid));
    assert_eq!(result["retained_evidence"], result["intervals"][0]["evidence"]);
    app.get(format!("/api/reading-variants/{variant}/observations/2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("numeric_value", stored)
        .assert_json_path("value_status", "numeric");
    Ok(())
}

#[laravel::test]
async fn decimal_plain_digit_boundaries_preserve_exact_values_through_postgres(
    app: Application,
) -> laravel::Result<()> {
    for (input, plain) in [
        (
            "123456789012345678901234e1000".to_string(),
            format!("123456789012345678901234{}", "0".repeat(1000)),
        ),
        (
            format!("-0.{}1e-1000", "0".repeat(22)),
            format!("-0.{}1", "0".repeat(1022)),
        ),
        ("0e1000".to_string(), "0".to_string()),
        (
            "5.123456789012345678901234567890".to_string(),
            "5.123456789012345678901234567890".to_string(),
        ),
    ] {
        let s = setup(&app).await?;
        let variant = receive(&s, "boundary", &input).await?;
        let result = coverage(&app, &s).await;
        assert_eq!(result["covered_microseconds"], 3_600_000_000_i64, "{input}");
        assert_eq!(result["intervals"][0]["numeric_value"], plain, "{input}");
        app.post(format!("/api/reading-variants/{variant}/observations"))
            .token(&s.token)
            .json(correction(&input))
            .await
            .assert_ok()
            .assert_json_path("numeric_value", plain);
    }
    Ok(())
}
