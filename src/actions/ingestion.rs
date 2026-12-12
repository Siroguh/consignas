use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    protocol_version: String,
    batch_key: String,
    epoch_key: String,
    lane: String,
    items: Vec<Box<RawValue>>,
}

#[derive(Deserialize)]
struct Report {
    entity_key: String,
    namespace: String,
    event_key: String,
    state: String,
    unit: Option<String>,
    timestamp: String,
}

pub struct Receipt {
    pub conflict: bool,
    pub body: Value,
}

#[derive(db::FromRow)]
struct StoredBatch {
    id: i64,
    payload: Vec<u8>,
    payload_sha256: Vec<u8>,
    #[db(json)]
    receipt: Value,
}

pub async fn receive(source: i64, payload: &[u8]) -> laravel::Result<Receipt> {
    if payload.len() > 1024 * 1024 {
        return Err(laravel::abort(413));
    }
    // Evidence and identities must bypass the form middleware's string transformations...
    let batch: Batch = serde_json::from_slice(payload).map_err(|_| laravel::abort(422))?;
    if batch.protocol_version != "1"
        || !matches!(batch.lane.as_str(), "live" | "history")
        || !valid_key(&batch.batch_key)
        || !valid_key(&batch.epoch_key)
        || batch.items.is_empty()
        || batch.items.len() > 500
    {
        return Err(laravel::abort(422));
    }

    let received_at: Timestamp = laravel::now().into();
    let digest = Sha256::digest(payload);
    let hash: &[u8] = &digest;
    let count = batch.items.len() as i32;

    db::transaction_with_attempts(3, async |_| {
        db::query!("SELECT id FROM sources WHERE id = {source} AND archived_at IS NULL FOR UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(401)?;

        let mode = super::reading_windows::mode(source).await?;
        if mode.as_deref() == Some("compacting") {
            return Err(laravel::abort(503));
        }
        let compact = mode.as_deref() == Some("five_minute");
        let stored_payload = if compact { b"{}".as_slice() } else { payload };

        let inserted = db::query!(
            "INSERT INTO ingestion_batches
                (source_id, batch_key, protocol_version, lane, received_at, payload, payload_sha256, item_count)
             VALUES ({source}, {batch.batch_key}, {batch.protocol_version}, {batch.lane},
                     {received_at}, {stored_payload}, {hash}, {count})
             ON CONFLICT (source_id, batch_key) DO NOTHING RETURNING id"
        )
        .scalar::<i64>()
        .await?;

        let Some(batch_id) = inserted else {
            let stored: StoredBatch = db::query!(
                "SELECT id, payload, payload_sha256, receipt FROM ingestion_batches
                 WHERE source_id = {source} AND batch_key = {batch.batch_key}"
            )
            .select_one_as()
            .await?
            .or_abort(500)?;
            if stored.payload == payload || (stored.receipt["compacted"] == true && stored.payload_sha256 == hash) {
                let mut body = stored.receipt;
                if body["compacted"] == true && !body["review_required"].is_boolean() {
                    body["review_required"] = json!(
                        db::query!(
                            "SELECT EXISTS(SELECT 1 FROM ingestion_batch_items
                        WHERE batch_id={stored.id} AND disposition IN ('conflict','quarantined'))"
                        )
                        .scalar::<bool>()
                        .await?
                        .unwrap_or(true)
                    );
                }
                return Ok(Receipt { conflict: false, body });
            }
            db::query!(
                "INSERT INTO ingestion_conflicts
                    (batch_id, incoming_payload, incoming_sha256, received_at, reason)
                 VALUES ({stored.id}, {stored_payload}, {hash}, {received_at}, 'batch_key_reused')
                 ON CONFLICT (batch_id, incoming_sha256) DO NOTHING"
            )
            .insert()
            .await?;
            return Ok(Receipt {
                conflict: true,
                body: json!({"error": "batch_key_reused", "batch_key": batch.batch_key, "custody": false}),
            });
        };

        let epoch =
            db::query!("SELECT id FROM source_epochs WHERE source_id = {source} AND epoch_key = {batch.epoch_key}")
                .scalar::<i64>()
                .await?
                .or_abort(422)?;

        let prepared = prepare_items(source, &batch.items, compact).await?;
        let mut body = json!({
            "protocol_version": "1", "source_id": source, "epoch_key": batch.epoch_key,
            "batch_key": batch.batch_key, "batch_id": batch_id, "lane": batch.lane,
            "payload_sha256": hex::encode(hash), "custody": true,
            "item_count": count,
        });
        if compact {
            let review = super::reading_backfill::apply(epoch, &prepared).await?;
            body["window_backfill"] = json!(true);
            body["compacted"] = json!(true);
            body["retention"] = json!(super::reading_windows::POLICY);
            body["review_required"] = json!(review);
        } else {
            body["items"] = json!(receive_items(source, epoch, batch_id, &prepared, received_at).await?);
        }
        db::query!("UPDATE ingestion_batches SET receipt = {body}, sealed_at = {received_at} WHERE id = {batch_id}")
            .update()
            .await?;

        if compact {
            super::reading_backfill::complete(batch_id, body["review_required"] == true).await?;
        }

        Ok(Receipt { conflict: false, body })
    })
    .await
}

#[derive(db::FromRow)]
struct Sensor {
    id: i64,
    entity_key: String,
    metric: String,
}

#[derive(Serialize, db::FromRow)]
struct ItemReceipt {
    ordinal: i32,
    disposition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn prepare_items(source: i64, items: &[Box<RawValue>], compact: bool) -> laravel::Result<Value> {
    let sensors = db::query!("SELECT id, entity_key, metric FROM sensors WHERE source_id = {source}")
        .select_as::<Sensor>()
        .await?
        .into_iter()
        .map(|sensor| (sensor.entity_key, (sensor.id, sensor.metric)))
        .collect::<std::collections::HashMap<_, _>>();
    let mut prepared = Vec::with_capacity(items.len());
    for (ordinal, raw) in items.iter().enumerate() {
        let payload = raw.get().as_bytes();
        let mut item = json!({"ordinal": ordinal});
        if !compact {
            item["payload_hex"] = json!(hex::encode(payload));
        }
        let report = serde_json::from_str::<Report>(raw.get()).ok().filter(|report| {
            valid_key(&report.entity_key)
                && valid_key(&report.namespace)
                && valid_key(&report.event_key)
                && !report.state.contains('\0')
                && !report.timestamp.contains('\0')
                && report.unit.as_ref().is_none_or(|unit| !unit.contains('\0'))
        });
        match report {
            None => item["error_code"] = json!("invalid_report"),
            Some(report) => match sensors.get(&report.entity_key) {
                None => item["error_code"] = json!("unknown_sensor"),
                Some((sensor, metric)) => {
                    item["sensor_id"] = json!(sensor);
                    item["namespace"] = json!(report.namespace);
                    item["event_key"] = json!(report.event_key);
                    if compact {
                        let unit = if metric == "temperature" { "°C" } else { "%" };
                        if report.unit.as_deref() == Some(unit) {
                            item["value"] = json!(super::observation_numeric::parse(report.state.trim()).ok());
                        }
                    } else {
                        item["state"] = json!(report.state);
                        item["unit"] = json!(report.unit);
                        item["timestamp"] = json!(report.timestamp);
                    }
                    item["observed_at"] = json!(report.timestamp.parse::<Timestamp>().ok());
                    item["hash_hex"] = json!(hex::encode(Sha256::digest(payload)));
                }
            },
        }
        prepared.push(item);
    }
    Ok(Value::Array(prepared))
}

async fn receive_items(
    source: i64,
    epoch: i64,
    batch: i64,
    prepared: &Value,
    received_at: Timestamp,
) -> laravel::Result<Vec<ItemReceipt>> {
    db::query!(
        "INSERT INTO readings
            (source_id, source_epoch_id, sensor_id, identity_namespace, source_event_key, first_batch_id)
         SELECT DISTINCT {source}, {epoch}, i.sensor_id, i.namespace, i.event_key, {batch}
         FROM jsonb_to_recordset({prepared}::jsonb)
             AS i(sensor_id bigint, namespace text, event_key text, error_code text)
         WHERE i.error_code IS NULL
         ORDER BY i.sensor_id, i.namespace, i.event_key
         ON CONFLICT (source_epoch_id, sensor_id, identity_namespace, source_event_key) DO NOTHING"
    )
    .insert()
    .await?;

    db::query!(
        "INSERT INTO reading_variants
            (reading_id, source_id, first_batch_id, raw_payload, raw_state, raw_unit, source_timestamp,
             observed_at, received_at, payload_sha256, canonicalization_version)
         SELECT DISTINCT ON (r.id, i.hash_hex)
             r.id, {source}, {batch}, decode(i.payload_hex, 'hex'), i.state, i.unit, i.timestamp,
             i.observed_at, {received_at}, decode(i.hash_hex, 'hex'), 'json-bytes-v1'
         FROM jsonb_to_recordset({prepared}::jsonb) AS i(
             ordinal integer, sensor_id bigint, namespace text, event_key text, payload_hex text,
             state text, unit text, timestamp text, observed_at timestamptz, hash_hex text, error_code text)
         JOIN readings r ON r.source_epoch_id = {epoch} AND r.sensor_id = i.sensor_id
             AND r.identity_namespace = i.namespace AND r.source_event_key = i.event_key
         WHERE i.error_code IS NULL
         ORDER BY r.id, i.hash_hex, i.ordinal
         ON CONFLICT (reading_id, payload_sha256, canonicalization_version) DO NOTHING"
    )
    .insert()
    .await?;

    let mut receipts = db::query!(
        "WITH evidence AS (
            SELECT i.*, r.id AS reading_id, r.first_batch_id AS reading_batch,
                v.id AS variant_id, v.first_batch_id AS variant_batch,
                CASE WHEN i.error_code IS NOT NULL THEN i.error_code
                     WHEN v.raw_payload <> decode(i.payload_hex, 'hex') THEN 'digest_collision'
                END AS failure
            FROM jsonb_to_recordset({prepared}::jsonb) AS i(
                ordinal integer, sensor_id bigint, namespace text, event_key text,
                payload_hex text, hash_hex text, error_code text)
            LEFT JOIN readings r ON r.source_epoch_id = {epoch} AND r.sensor_id = i.sensor_id
                AND r.identity_namespace = i.namespace AND r.source_event_key = i.event_key
            LEFT JOIN reading_variants v ON v.reading_id = r.id
                AND v.payload_sha256 = decode(i.hash_hex, 'hex') AND v.canonicalization_version = 'json-bytes-v1'
        ), ranked AS (
            SELECT *,
                min(ordinal) FILTER (WHERE failure IS NULL) OVER (PARTITION BY reading_id) AS first_reading,
                min(ordinal) FILTER (WHERE failure IS NULL) OVER (PARTITION BY variant_id) AS first_variant
            FROM evidence
        )
        INSERT INTO ingestion_batch_items
            (batch_id, ordinal, source_id, reading_id, variant_id, disposition, quarantine_payload, error_code)
        SELECT {batch}, ordinal, {source},
            CASE WHEN failure IS NULL THEN reading_id END,
            CASE WHEN failure IS NULL THEN variant_id END,
            CASE WHEN failure IS NOT NULL THEN 'quarantined'
                 WHEN variant_batch <> {batch} OR ordinal <> first_variant THEN 'duplicate'
                 WHEN reading_batch = {batch} AND ordinal = first_reading THEN 'new'
                 ELSE 'conflict' END,
            CASE WHEN failure IS NOT NULL THEN decode(payload_hex, 'hex') END, failure
        FROM ranked ORDER BY ordinal
        RETURNING ordinal, disposition, reading_id, variant_id, error_code AS error"
    )
    .insert_returning_all_as::<ItemReceipt>()
    .await?;
    receipts.sort_by_key(|item| item.ordinal);
    Ok(receipts)
}

fn valid_key(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 255 && !value.contains('\0')
}
