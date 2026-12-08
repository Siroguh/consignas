use laravel::db;
use laravel::testing::prelude::*;

struct Source {
    id: i64,
    epoch: i64,
    sensor: i64,
}

async fn source(installation: &str) -> laravel::Result<Source> {
    let id = db::query!(
        "INSERT INTO sources (installation_key, name) VALUES ({installation}::uuid, 'Home Assistant') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let epoch = db::query!(
        "INSERT INTO source_epochs (source_id, epoch_key, identity_contract)
         VALUES ({id}, 'recorder-1', jsonb_build_object('version', 1)) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let sensor = db::query!(
        "INSERT INTO sensors (source_id, entity_key, metric, name)
         VALUES ({id}, 'sensor.temperature', 'temperature', 'Temperature') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(Source { id, epoch, sensor })
}

async fn batch(source: &Source, key: &str, count: i32, lane: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        "INSERT INTO ingestion_batches
            (source_id, batch_key, protocol_version, lane, received_at, payload, payload_sha256, item_count)
         VALUES ({source.id}, {key}, '1', {lane}, '2026-12-08T10:00:00Z',
                 convert_to('batch', 'UTF8'), decode(repeat('ab', 32), 'hex'), {count}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn reading(source: &Source, batch: i64, key: &str) -> laravel::Result<i64> {
    Ok(db::query!(
        "INSERT INTO readings
            (source_id, source_epoch_id, sensor_id, identity_namespace, source_event_key, first_batch_id)
         VALUES ({source.id}, {source.epoch}, {source.sensor}, 'ha-report', {key}, {batch}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn variant(
    source: &Source,
    batch: i64,
    reading: i64,
    state: &str,
    hash_byte: &str,
    observed: Option<&str>,
) -> laravel::Result<i64> {
    Ok(db::query!(
        "INSERT INTO reading_variants
            (reading_id, source_id, first_batch_id, raw_payload, raw_state, source_timestamp,
             observed_at, received_at, payload_sha256, canonicalization_version)
         VALUES ({reading}, {source.id}, {batch}, convert_to({state}, 'UTF8'), {state},
                 'source timestamp literal', {observed}::timestamptz, '2026-12-08T10:00:00Z',
                 decode(repeat({hash_byte}, 32), 'hex'), '1') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn item(
    source: &Source,
    batch: i64,
    ordinal: i32,
    reading: i64,
    variant: i64,
    disposition: &str,
) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO ingestion_batch_items (batch_id, ordinal, source_id, reading_id, variant_id, disposition)
         VALUES ({batch}, {ordinal}, {source.id}, {reading}, {variant}, {disposition})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn seal(batch: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE ingestion_batches SET receipt = jsonb_build_object('stored', true),
         sealed_at = CURRENT_TIMESTAMP WHERE id = {batch}"
    )
    .update()
    .await?;
    Ok(())
}

async fn quarantine(source: &Source, batch: i64, ordinal: i32) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO ingestion_batch_items
            (batch_id, ordinal, source_id, disposition, quarantine_payload, error_code)
         VALUES ({batch}, {ordinal}, {source.id}, 'quarantined', convert_to('unidentified', 'UTF8'), 'missing_identity')"
    )
    .insert()
    .await?;
    Ok(())
}

async fn rejected(sql: &'static str, bindings: &[i64], expected: &str) {
    let result: laravel::Result<()> = db::transaction(async |tx| {
        let mut query = tx.query(sql);
        for value in bindings {
            query = query.bind(*value);
        }
        query.statement().await?;
        Ok(())
    })
    .await;
    let error = result.expect_err("The database must reject this evidence mutation");
    assert!(error.to_string().contains(expected), "Unexpected error: {error}");
}

#[laravel::test]
async fn distinct_equal_reports_remain_distinct(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "equal-values", 2, "live").await?;
    for (ordinal, key) in ["report-a", "report-b"].iter().enumerate() {
        let reading = reading(&source, batch, key).await?;
        let variant = variant(
            &source,
            batch,
            reading,
            "5.2",
            "ab",
            Some("2026-12-08T09:00:00.123456Z"),
        )
        .await?;
        item(&source, batch, ordinal as i32, reading, variant, "new").await?;
    }
    seal(batch).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;

    app.assert_database_count("readings", 2).await;
    app.assert_database_count("reading_variants", 2).await;
    app.assert_database_has("ingestion_work", json!({ "batch_id": batch, "state": "pending" }))
        .await;
    let precise = db::query!(
        "SELECT count(*) FROM reading_variants WHERE observed_at = '2026-12-08T09:00:00.123456Z'::timestamptz"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(precise, Some(2));
    Ok(())
}

#[laravel::test]
async fn live_and_history_can_reference_the_same_report(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let live = batch(&source, "live", 1, "live").await?;
    let reading = reading(&source, live, "report").await?;
    let variant = variant(&source, live, reading, "5.2", "ab", Some("2026-12-08T09:00:00Z")).await?;
    item(&source, live, 0, reading, variant, "new").await?;
    seal(live).await?;

    let history = batch(&source, "history", 1, "history").await?;
    item(&source, history, 0, reading, variant, "duplicate").await?;
    rejected(
        "INSERT INTO readings (source_id, source_epoch_id, sensor_id, identity_namespace, source_event_key, first_batch_id)
         VALUES ($1, $2, $3, 'ha-report', 'report', $4)",
        &[source.id, source.epoch, source.sensor, history],
        "unique constraint",
    )
    .await;
    seal(history).await?;
    rejected(
        "INSERT INTO ingestion_batches (source_id, batch_key, protocol_version, lane, received_at, payload, payload_sha256, item_count)
         VALUES ($1, 'live', '1', 'live', CURRENT_TIMESTAMP, ''::bytea, decode(repeat('ab', 32), 'hex'), 1)",
        &[source.id],
        "unique constraint",
    )
    .await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    app.assert_database_count("readings", 1).await;
    app.assert_database_count("ingestion_batch_items", 2).await;
    Ok(())
}

#[laravel::test]
async fn conflicting_payloads_preserve_both_versions_of_the_evidence(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let first = batch(&source, "first", 1, "live").await?;
    let reading = reading(&source, first, "report").await?;
    let original = variant(&source, first, reading, "4", "ab", Some("2026-12-08T09:00:00Z")).await?;
    item(&source, first, 0, reading, original, "new").await?;
    seal(first).await?;

    let second = batch(&source, "second", 1, "history").await?;
    let conflicting = variant(&source, second, reading, "14", "cd", Some("2026-12-08T09:00:00Z")).await?;
    item(&source, second, 0, reading, conflicting, "conflict").await?;
    seal(second).await?;
    db::query!(
        "INSERT INTO ingestion_conflicts (batch_id, incoming_payload, incoming_sha256, received_at, reason)
         VALUES ({first}, convert_to('different batch body', 'UTF8'), decode(repeat('cd', 32), 'hex'),
                 CURRENT_TIMESTAMP, 'batch_key_reused')"
    )
    .insert()
    .await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;

    app.assert_database_count("readings", 1).await;
    app.assert_database_has("reading_variants", json!({ "id": original, "raw_state": "4" }))
        .await;
    app.assert_database_has("reading_variants", json!({ "id": conflicting, "raw_state": "14" }))
        .await;
    app.assert_database_count("ingestion_conflicts", 1).await;
    Ok(())
}

#[laravel::test]
async fn unavailable_reports_and_unidentified_items_are_retained(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "invalid", 2, "live").await?;
    let reading = reading(&source, batch, "unavailable").await?;
    let variant = variant(&source, batch, reading, "unavailable", "ab", None).await?;
    item(&source, batch, 0, reading, variant, "new").await?;
    quarantine(&source, batch, 1).await?;
    seal(batch).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    app.assert_database_has(
        "reading_variants",
        json!({ "id": variant, "raw_state": "unavailable", "observed_at": null }),
    )
    .await;
    app.assert_database_has(
        "ingestion_batch_items",
        json!({ "batch_id": batch, "ordinal": 1, "disposition": "quarantined" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn incomplete_receipts_cannot_be_sealed_or_committed(_app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "incomplete", 2, "live").await?;
    quarantine(&source, batch, 0).await?;
    rejected("SET CONSTRAINTS ALL IMMEDIATE", &[], "unfinished ingestion receipt").await;
    rejected(
        "UPDATE ingestion_batches SET receipt = jsonb_build_object('stored', true), sealed_at = CURRENT_TIMESTAMP WHERE id = $1",
        &[batch],
        "every batch ordinal",
    )
    .await;
    quarantine(&source, batch, 1).await?;
    seal(batch).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test]
async fn sealed_evidence_cannot_be_rewritten_removed_or_extended(_app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "sealed", 1, "live").await?;
    let reading = reading(&source, batch, "report").await?;
    let variant = variant(&source, batch, reading, "4", "ab", None).await?;
    item(&source, batch, 0, reading, variant, "new").await?;
    seal(batch).await?;

    rejected(
        "UPDATE reading_variants SET raw_state = '14' WHERE id = $1",
        &[variant],
        "cannot be changed",
    )
    .await;
    rejected("DELETE FROM readings WHERE id = $1", &[reading], "cannot be changed").await;
    rejected(
        "UPDATE ingestion_batches SET item_count = 2 WHERE id = $1",
        &[batch],
        "cannot be changed",
    )
    .await;
    rejected(
        "INSERT INTO ingestion_batch_items (batch_id, ordinal, source_id, reading_id, variant_id, disposition)
         VALUES ($1, 1, $2, $3, $4, 'duplicate')",
        &[batch, source.id, reading, variant],
        "sealed or missing batch",
    )
    .await;
    rejected("TRUNCATE ingestion_conflicts", &[], "cannot be changed").await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test]
async fn failed_custody_rolls_back_originals_and_pending_work(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let result: laravel::Result<()> = db::transaction(async |_tx| {
        let batch = batch(&source, "rolled-back", 1, "live").await?;
        let reading = reading(&source, batch, "report").await?;
        let variant = variant(&source, batch, reading, "5", "ab", None).await?;
        item(&source, batch, 0, reading, variant, "new").await?;
        seal(batch).await?;
        db::query!("SELECT 1 / 0").statement().await?;
        Ok(())
    })
    .await;
    assert!(result.is_err());
    app.assert_database_count("ingestion_batches", 0).await;
    app.assert_database_count("readings", 0).await;
    app.assert_database_count("reading_variants", 0).await;
    app.assert_database_count("ingestion_work", 0).await;
    Ok(())
}

#[laravel::test]
async fn a_receipt_cannot_claim_evidence_from_another_source(_app: Application) -> laravel::Result<()> {
    let first = source("00000000-0000-0000-0000-000000000001").await?;
    let second = source("00000000-0000-0000-0000-000000000002").await?;
    let batch = batch(&first, "source-one", 1, "live").await?;
    rejected(
        "INSERT INTO readings (source_id, source_epoch_id, sensor_id, identity_namespace, source_event_key, first_batch_id)
         VALUES ($1, $2, $3, 'ha-report', 'foreign', $4)",
        &[first.id, first.epoch, second.sensor, batch],
        "foreign key constraint",
    )
    .await;
    quarantine(&first, batch, 0).await?;
    seal(batch).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test]
async fn new_source_epochs_do_not_collapse_reused_event_ids(app: Application) -> laravel::Result<()> {
    let mut source = source("00000000-0000-0000-0000-000000000001").await?;
    for key in ["before-restore", "after-restore"] {
        let batch = batch(&source, key, 1, "live").await?;
        let reading = reading(&source, batch, "1").await?;
        let variant = variant(&source, batch, reading, "5", "ab", None).await?;
        item(&source, batch, 0, reading, variant, "new").await?;
        seal(batch).await?;
        if key == "before-restore" {
            source.epoch = db::query!(
                "INSERT INTO source_epochs (source_id, epoch_key, identity_contract)
                 VALUES ({source.id}, 'recorder-restored', jsonb_build_object('version', 1)) RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .unwrap();
        }
    }
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    app.assert_database_count("readings", 2).await;
    Ok(())
}

#[laravel::test]
async fn work_cannot_disappear_or_move_its_lease_backwards(_app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "work", 1, "live").await?;
    rejected(
        "UPDATE ingestion_work SET state = 'blocked' WHERE batch_id = $1",
        &[batch],
        "unfinished receipt",
    )
    .await;
    quarantine(&source, batch, 0).await?;
    seal(batch).await?;
    db::query!(
        "UPDATE ingestion_work SET state = 'running', attempts = 1, lease_token = 1,
         leased_until = CURRENT_TIMESTAMP + INTERVAL '1 minute' WHERE batch_id = {batch}"
    )
    .update()
    .await?;
    rejected(
        "UPDATE ingestion_work SET lease_token = 0 WHERE batch_id = $1",
        &[batch],
        "cannot go backwards",
    )
    .await;
    rejected(
        "DELETE FROM ingestion_work WHERE batch_id = $1",
        &[batch],
        "cannot be changed",
    )
    .await;
    db::query!(
        "UPDATE ingestion_work SET state = 'completed', leased_until = NULL,
         completed_at = CURRENT_TIMESTAMP WHERE batch_id = {batch}"
    )
    .update()
    .await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    Ok(())
}

#[laravel::test]
async fn recovery_pages_account_for_all_items_and_remain_sealed(app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "recovery", 1, "history").await?;
    quarantine(&source, batch, 0).await?;
    seal(batch).await?;
    let import = db::query!(
        "INSERT INTO history_imports (source_id, source_epoch_id, sensor_id, requested_from, requested_to)
         VALUES ({source.id}, {source.epoch}, {source.sensor}, '2026-12-01T00:00:00Z', '2026-12-08T00:00:00Z') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let page = db::query!(
        "INSERT INTO history_pages (import_id, source_id, page_key, sequence, queried_at, result_count, coverage_note)
         VALUES ({import}, {source.id}, 'page-1', 0, CURRENT_TIMESTAMP, 1, 'Recorder reports only retained events') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    rejected(
        "UPDATE history_pages SET sealed_at = CURRENT_TIMESTAMP WHERE id = $1",
        &[page],
        "durable custody",
    )
    .await;
    db::query!("INSERT INTO history_page_batches (page_id, batch_id, source_id) VALUES ({page}, {batch}, {source.id})")
        .insert()
        .await?;
    db::query!("UPDATE history_pages SET sealed_at = CURRENT_TIMESTAMP WHERE id = {page}")
        .update()
        .await?;
    rejected(
        "UPDATE history_pages SET result_count = 2 WHERE id = $1",
        &[page],
        "cannot be changed",
    )
    .await;
    rejected(
        "INSERT INTO history_page_batches (page_id, batch_id, source_id) VALUES ($1, $2, $3)",
        &[page, batch, source.id],
        "sealed or missing history page",
    )
    .await;

    let empty = db::query!(
        "INSERT INTO history_pages (import_id, source_id, page_key, sequence, queried_at, result_count, coverage_note)
         VALUES ({import}, {source.id}, 'empty', 1, CURRENT_TIMESTAMP, 0, 'No retained events; not proof of coverage') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!("UPDATE history_pages SET sealed_at = CURRENT_TIMESTAMP WHERE id = {empty}")
        .update()
        .await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    app.assert_database_count("history_pages", 2).await;
    app.assert_database_has("ingestion_work", json!({ "batch_id": batch, "state": "pending" }))
        .await;
    Ok(())
}

#[laravel::test]
async fn unreceipted_evidence_is_not_committable(_app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let batch = batch(&source, "orphan", 1, "live").await?;
    let reading = reading(&source, batch, "orphan").await?;
    variant(&source, batch, reading, "5", "ab", None).await?;
    quarantine(&source, batch, 0).await?;
    seal(batch).await?;
    rejected("SET CONSTRAINTS ALL IMMEDIATE", &[], "must appear in its receipt").await;
    Ok(())
}

#[laravel::test]
async fn a_history_page_cannot_substitute_another_sensors_data(_app: Application) -> laravel::Result<()> {
    let source = source("00000000-0000-0000-0000-000000000001").await?;
    let other_sensor = db::query!(
        "INSERT INTO sensors (source_id, entity_key, metric, name)
         VALUES ({source.id}, 'sensor.other_temperature', 'temperature', 'Other sensor') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let batch = batch(&source, "wrong-sensor", 1, "history").await?;
    let reading = reading(&source, batch, "report").await?;
    let variant = variant(&source, batch, reading, "5", "ab", None).await?;
    item(&source, batch, 0, reading, variant, "new").await?;
    seal(batch).await?;
    let import = db::query!(
        "INSERT INTO history_imports (source_id, source_epoch_id, sensor_id, requested_from, requested_to)
         VALUES ({source.id}, {source.epoch}, {other_sensor}, '2026-12-01T00:00:00Z', '2026-12-08T00:00:00Z') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let page = db::query!(
        "INSERT INTO history_pages (import_id, source_id, page_key, sequence, queried_at, result_count, coverage_note)
         VALUES ({import}, {source.id}, 'wrong', 0, CURRENT_TIMESTAMP, 1, 'Wrong sensor') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!("INSERT INTO history_page_batches (page_id, batch_id, source_id) VALUES ({page}, {batch}, {source.id})")
        .insert()
        .await?;
    rejected(
        "UPDATE history_pages SET sealed_at = CURRENT_TIMESTAMP WHERE id = $1",
        &[page],
        "requested sensor and epoch",
    )
    .await;
    Ok(())
}
