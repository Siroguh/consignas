use app::actions::ingestion::receive;
use app::actions::ingestion_processing::{self as processing, Outcome};
use app::actions::ingestion_sources::{Enrollment, Sensor, enroll};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn source() -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ('00000000-0000-0000-0000-000000000001','Legacy source')"
    )
    .insert()
    .await?;
    enroll(&Enrollment {
        installation_key: "00000000-0000-0000-0000-000000000001".into(),
        name: "Home Assistant".into(),
        epoch_key: "capture-v1".into(),
        sensors: vec![Sensor {
            entity_key: "sensor.temperature".into(),
            name: "Temperature".into(),
            metric: "temperature".into(),
        }],
    })
    .await
}

fn report(key: &str, state: &str) -> Value {
    json!({
        "entity_key": "sensor.temperature", "namespace": "ha-report-v1", "event_key": key,
        "state": state, "unit": "°C", "timestamp": "2026-12-08T10:00:00.123456Z",
    })
}

async fn batch(source: i64, key: &str, lane: &str, items: Vec<Value>) -> laravel::Result<i64> {
    let payload = serde_json::to_vec(&json!({
        "protocol_version": "1", "batch_key": key, "epoch_key": "capture-v1", "lane": lane, "items": items,
    }))?;
    Ok(receive(source, &payload).await?.body["batch_id"].as_i64().unwrap())
}

#[laravel::test]
async fn report_interpretation_preserves_precision_and_unusable_evidence(app: Application) -> laravel::Result<()> {
    let source = source().await?;
    let mut bad_time = report("bad-time", "8.1");
    bad_time["timestamp"] = json!("broken clock");
    batch(
        source,
        "values",
        "live",
        vec![
            report("exact", " 5.123456789012345678901234567890 "),
            report("unknown", "unknown"),
            report("unavailable", "unavailable"),
            report("nan", "NaN"),
            report("text", "invalid"),
            bad_time,
        ],
    )
    .await?;
    assert_eq!(processing::run(10).await?, 1);
    app.assert_database_count("observation_versions", 6).await;
    let exact = db::query!(
        "SELECT o.numeric_value::text FROM observation_versions o
         JOIN readings r ON r.id = o.reading_id WHERE r.source_event_key = 'exact'"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(exact.as_deref(), Some("5.123456789012345678901234567890"));
    app.assert_database_has(
        "reading_variants",
        json!({"raw_state": " 5.123456789012345678901234567890 "}),
    )
    .await;
    app.assert_database_has(
        "observation_versions",
        json!({"value_status": "unknown", "numeric_value": null}),
    )
    .await;
    app.assert_database_has(
        "observation_versions",
        json!({"value_status": "unavailable", "numeric_value": null}),
    )
    .await;
    let invalid = db::query!("SELECT count(*) FROM observation_versions WHERE value_status = 'invalid'")
        .scalar::<i64>()
        .await?;
    assert_eq!(invalid, Some(2));
    app.assert_database_has(
        "observation_versions",
        json!({"value_status": "numeric", "observed_at": null}),
    )
    .await;
    app.assert_database_has("ingestion_work", json!({"state": "completed"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn duplicate_batches_share_interpretations_but_conflicting_variants_do_not(
    app: Application,
) -> laravel::Result<()> {
    let source = source().await?;
    for key in ["first", "retry"] {
        batch(source, key, "live", vec![report("report", "5")]).await?;
    }
    batch(source, "contradiction", "history", vec![report("report", "9")]).await?;
    assert_eq!(processing::run(10).await?, 3);
    assert_eq!(processing::run(10).await?, 0);
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("reading_variants", 2).await;
    app.assert_database_count("observation_versions", 2).await;
    let values = db::query!("SELECT numeric_value::text FROM observation_versions ORDER BY numeric_value")
        .select_as::<String>()
        .await?;
    assert_eq!(values, ["5", "9"]);
    Ok(())
}

#[laravel::test]
async fn an_expired_worker_cannot_publish_or_reset_its_replacement(app: Application) -> laravel::Result<()> {
    let source = source().await?;
    batch(source, "lease", "live", vec![report("report", "5")]).await?;
    let expired = processing::claim("live").await?.unwrap();
    assert!(processing::claim("live").await?.is_none());
    app.travel(61.seconds());
    assert_eq!(processing::process(&expired).await?, Outcome::LostLease);
    app.assert_database_count("observation_versions", 0).await;
    let replacement = processing::claim("live").await?.unwrap();
    assert_eq!(replacement.batch_id, expired.batch_id);
    assert_eq!(replacement.lease_token, expired.lease_token + 1);
    assert_eq!(processing::process(&expired).await?, Outcome::LostLease);
    assert!(!processing::retry(&expired).await?);
    assert_eq!(processing::process(&replacement).await?, Outcome::Completed);
    app.assert_database_count("observation_versions", 1).await;
    app.assert_database_has("ingestion_work", json!({"attempts": 2, "state": "completed"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn quarantined_items_block_the_work_without_hiding_usable_interpretations(
    app: Application,
) -> laravel::Result<()> {
    let source = source().await?;
    let batch = batch(
        source,
        "mixed",
        "live",
        vec![json!({"unidentified": true}), report("ok", "5")],
    )
    .await?;
    let claim = processing::claim("live").await?.unwrap();
    assert_eq!(processing::process(&claim).await?, Outcome::Blocked);
    app.assert_database_count("observation_versions", 1).await;
    app.assert_database_has("ingestion_work", json!({
        "batch_id": batch, "state": "blocked", "last_error": "quarantined_items_require_review", "completed_at": null,
    })).await;
    assert!(processing::claim("live").await?.is_none());
    Ok(())
}

#[laravel::test]
async fn rolled_back_processing_keeps_both_effects_and_progress_pending(app: Application) -> laravel::Result<()> {
    let source = source().await?;
    batch(source, "rollback", "live", vec![report("report", "5")]).await?;
    let claim = processing::claim("live").await?.unwrap();
    let result: laravel::Result<()> = db::transaction(async |_| {
        assert_eq!(processing::process(&claim).await?, Outcome::Completed);
        Err(laravel::abort(500))
    })
    .await;
    assert!(result.is_err());
    app.assert_database_count("observation_versions", 0).await;
    app.assert_database_has("ingestion_work", json!({"state": "running", "completed_at": null}))
        .await;
    assert!(processing::retry(&claim).await?);
    assert!(processing::claim("live").await?.is_none());
    app.travel(61.seconds());
    assert_eq!(processing::run(1).await?, 1);
    app.assert_database_count("observation_versions", 1).await;
    Ok(())
}

#[laravel::test]
async fn live_processing_has_priority_while_history_keeps_a_turn(_app: Application) -> laravel::Result<()> {
    let source = source().await?;
    for ordinal in 0..4 {
        batch(
            source,
            &format!("history-{ordinal}"),
            "history",
            vec![report(&format!("h-{ordinal}"), "5")],
        )
        .await?;
        batch(
            source,
            &format!("live-{ordinal}"),
            "live",
            vec![report(&format!("l-{ordinal}"), "5")],
        )
        .await?;
    }
    assert_eq!(processing::run(4).await?, 4);
    let live = db::query!(
        "SELECT count(*) FROM ingestion_work w JOIN ingestion_batches b ON b.id = w.batch_id
         WHERE b.lane = 'live' AND w.state = 'completed'"
    )
    .scalar::<i64>()
    .await?;
    let history = db::query!(
        "SELECT count(*) FROM ingestion_work w JOIN ingestion_batches b ON b.id = w.batch_id
         WHERE b.lane = 'history' AND w.state = 'completed'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(live, Some(3));
    assert_eq!(history, Some(1));
    Ok(())
}

#[laravel::test]
async fn observation_corrections_preserve_the_original_and_cannot_fork(_app: Application) -> laravel::Result<()> {
    let source = source().await?;
    batch(source, "revision", "live", vec![report("report", "5")]).await?;
    processing::run(1).await?;
    db::query!(
        "INSERT INTO observation_versions
            (source_id, reading_id, variant_id, revision, previous_id, change_key, actor_id, recorded_at,
             reason, normalizer_version, value_status, numeric_value, unit, observed_at)
         SELECT source_id, reading_id, variant_id, 2, id, 'correction', actor_id, recorded_at,
             'Correction with retained original', 'manual-v1', 'numeric', 6, unit, observed_at
         FROM observation_versions WHERE revision = 1"
    )
    .insert()
    .await?;
    let mutate: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE observation_versions SET numeric_value = 7 WHERE revision = 1")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(mutate.is_err());
    let fork: laravel::Result<()> = db::transaction(async |_| {
        db::query!(
            "INSERT INTO observation_versions
                (source_id, reading_id, variant_id, revision, previous_id, change_key, actor_id, recorded_at,
                 reason, normalizer_version, value_status, numeric_value, unit, observed_at)
             SELECT source_id, reading_id, variant_id, 3, previous_id, 'fork', actor_id, recorded_at,
                 'Invalid fork', 'manual-v1', 'numeric', 7, unit, observed_at
             FROM observation_versions WHERE revision = 2"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await;
    assert!(fork.is_err());
    batch(source, "after-correction", "live", vec![report("report", "5")]).await?;
    processing::run(1).await?;
    let values = db::query!("SELECT numeric_value::text FROM observation_versions ORDER BY revision")
        .select_as::<String>()
        .await?;
    assert_eq!(values, ["5", "6"]);
    Ok(())
}
