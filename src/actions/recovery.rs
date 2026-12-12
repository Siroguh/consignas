use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use sha2::{Digest, Sha256};

use super::ingestion::{self, Receipt};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    protocol_version: String,
    epoch_key: String,
    page_key: String,
    import_key: String,
    entity_key: String,
    requested_from: Timestamp,
    requested_to: Timestamp,
    sequence: i64,
    cursor_before: Value,
    cursor_after: Value,
    queried_at: Timestamp,
    coverage_note: String,
    completed: bool,
    batch: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureEvent {
    protocol_version: String,
    epoch_key: String,
    event_key: String,
    entity_key: Option<String>,
    kind: String,
    reported_at: Timestamp,
    details: Value,
}

#[derive(db::FromRow)]
struct Stored {
    id: i64,
    payload: Vec<u8>,
    payload_sha256: Vec<u8>,
    #[db(json)]
    receipt: Value,
}

pub async fn page(source: i64, payload: &[u8]) -> laravel::Result<Receipt> {
    let page: Page = parse(payload)?;
    if page.protocol_version != "1"
        || !key(&page.page_key)
        || !key(&page.import_key)
        || !key(&page.epoch_key)
        || !key(&page.entity_key)
        || page.sequence < 0
        || page.requested_from >= page.requested_to
        || page.coverage_note.trim().is_empty()
        || page.coverage_note.len() > 4000
        || page.coverage_note.contains('\0')
        || !(page.cursor_before.is_object() || page.cursor_before.is_null())
        || !(page.cursor_after.is_object() || page.cursor_after.is_null())
    {
        return Err(laravel::abort(422));
    }
    db::transaction_with_attempts(3, async |_| {
        let epoch = lock(source,&page.epoch_key).await?;
        let mode = super::reading_windows::mode(source).await?;
        if mode.as_deref() == Some("compacting") { return Err(laravel::abort(503)); }
        let compact = mode.as_deref() == Some("five_minute");
        if let Some(mut receipt) = replay(epoch,"history_page",&page.page_key,payload,compact).await? {
            // Older receipts may have rounded a Recorder cursor; the exact original remains authoritative...
            if !receipt.conflict { receipt.body["cursor_after"] = page.cursor_after.clone(); }
            return Ok(receipt);
        }
        let sensor = sensor(source,&page.entity_key).await?;
        let import = db::query!("INSERT INTO history_imports(source_id,source_epoch_id,sensor_id,requested_from,requested_to,import_key)
            VALUES ({source},{epoch},{sensor},{page.requested_from},{page.requested_to},{page.import_key})
            ON CONFLICT(source_epoch_id,import_key) DO NOTHING RETURNING id").scalar::<i64>().await?;
        let import = match import {
            Some(id) => id,
            None => db::query!("SELECT id FROM history_imports WHERE source_epoch_id = {epoch} AND import_key = {page.import_key}
                AND sensor_id = {sensor} AND requested_from = {page.requested_from} AND requested_to = {page.requested_to}")
                .scalar::<i64>().await?.or_abort(409)?,
        };
        let previous = db::query!("SELECT jsonb_build_object('sequence',p.sequence,
            'cursor',convert_from(r.payload,'UTF8')::jsonb->'cursor_after','completed',p.completed)
            FROM history_pages p JOIN recovery_receipts r ON r.page_id = p.id
            WHERE p.import_id = {import} ORDER BY p.sequence DESC LIMIT 1").scalar::<Value>().await?;
        match previous {
            None if page.sequence == 0 && page.cursor_before.is_null() => {},
            Some(previous) if previous["sequence"].as_i64().and_then(|n| n.checked_add(1)) == Some(page.sequence)
                && previous["cursor"] == page.cursor_before && previous["completed"] == false => {},
            _ => return Err(laravel::abort(409)),
        }
        if !page.completed && (page.cursor_after.is_null() || page.cursor_after == page.cursor_before) {
            return Err(laravel::abort(422));
        }
        let mut batch_receipt = Value::Null;
        if let Some(raw) = &page.batch {
            let batch: Value = serde_json::from_str(raw.get()).map_err(|_| laravel::abort(422))?;
            let items = batch["items"].as_array().or_abort(422)?;
            if batch["epoch_key"] != page.epoch_key || batch["lane"] != "history"
                || items.iter().any(|item| item["entity_key"] != page.entity_key) {
                return Err(laravel::abort(422));
            }
            let receipt = ingestion::receive(source,raw.get().as_bytes()).await?;
            if receipt.conflict { return Err(laravel::abort(409)); }
            batch_receipt = receipt.body;
        }
        let count = batch_receipt["item_count"].as_i64().unwrap_or(0);
        let now = laravel::now();
        let id = db::query!("INSERT INTO history_pages(import_id,source_id,page_key,sequence,cursor_before,cursor_after,
            queried_at,result_count,coverage_note,completed) VALUES ({import},{source},{page.page_key},{page.sequence},
            {page.cursor_before},{page.cursor_after},{page.queried_at},{count},{page.coverage_note},{page.completed}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        if let Some(batch) = batch_receipt["batch_id"].as_i64() {
            db::query!("INSERT INTO history_page_batches(page_id,batch_id,source_id) VALUES ({id},{batch},{source})").insert().await?;
        }
        db::query!("UPDATE history_pages SET sealed_at = {now} WHERE id = {id}").update().await?;
        let mut receipt = json!({"protocol_version":"1","source_id":source,"epoch_key":page.epoch_key,"kind":"history_page",
            "delivery_key":page.page_key,"custody":true,"payload_sha256":hex::encode(Sha256::digest(payload)),
            "import_id":import,"page_id":id,"sequence":page.sequence,"cursor_after":page.cursor_after,
            "completed":page.completed,"batch":batch_receipt});
        if compact {
            receipt["window_backfill"] = json!(true);
            receipt["compacted"] = json!(true);
            receipt["retention"] = json!(super::reading_windows::POLICY);
            receipt["review_required"] = json!(receipt["batch"]["review_required"] == true);
            receipt.as_object_mut().unwrap().remove("batch");
        }
        save(source,epoch,"history_page",&page.page_key,payload,&receipt,Some(id),None).await?;
        Ok(Receipt { conflict:false,body:receipt })
    }).await
}

pub async fn event(source: i64, payload: &[u8]) -> laravel::Result<Receipt> {
    let event: CaptureEvent = parse(payload)?;
    if event.protocol_version != "1"
        || !key(&event.epoch_key)
        || !key(&event.event_key)
        || event.entity_key.as_ref().is_some_and(|entity| !key(entity))
        || !event.details.is_object()
        || !matches!(
            event.kind.as_str(),
            "heartbeat"
                | "capture_paused"
                | "capture_resumed"
                | "storage_error"
                | "history_limitation"
                | "source_restart"
        )
    {
        return Err(laravel::abort(422));
    }
    db::transaction_with_attempts(3, async |_| {
        let epoch = lock(source,&event.epoch_key).await?;
        if let Some(receipt) = replay(epoch,"capture_event",&event.event_key,payload,false).await? { return Ok(receipt); }
        let sensor = match &event.entity_key { Some(entity) => Some(sensor(source,entity).await?), None => None };
        let now = laravel::now();
        let id = db::query!("INSERT INTO capture_events(source_id,source_epoch_id,sensor_id,event_key,kind,reported_at,received_at,details)
            VALUES ({source},{epoch},{sensor},{event.event_key},{event.kind},{event.reported_at},{now},{event.details}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        let receipt = json!({"protocol_version":"1","source_id":source,"epoch_key":event.epoch_key,"kind":"capture_event",
            "delivery_key":event.event_key,"custody":true,"payload_sha256":hex::encode(Sha256::digest(payload)),"capture_event_id":id});
        save(source,epoch,"capture_event",&event.event_key,payload,&receipt,None,Some(id)).await?;
        Ok(Receipt { conflict:false,body:receipt })
    }).await
}

fn parse<T: serde::de::DeserializeOwned>(payload: &[u8]) -> laravel::Result<T> {
    if payload.len() > 1024 * 1024 {
        return Err(laravel::abort(413));
    }
    serde_json::from_slice(payload).map_err(|_| laravel::abort(422))
}

fn key(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 255 && !value.contains('\0')
}

async fn lock(source: i64, epoch: &str) -> laravel::Result<i64> {
    db::query!("SELECT id FROM sources WHERE id = {source} AND archived_at IS NULL FOR UPDATE")
        .scalar::<i64>()
        .await?
        .or_abort(401)?;
    db::query!("SELECT id FROM source_epochs WHERE source_id = {source} AND epoch_key = {epoch}")
        .scalar::<i64>()
        .await?
        .or_abort(422)
}

async fn sensor(source: i64, entity: &str) -> laravel::Result<i64> {
    db::query!("SELECT id FROM sensors WHERE source_id = {source} AND entity_key = {entity}")
        .scalar::<i64>()
        .await?
        .or_abort(422)
}

async fn replay(
    epoch: i64,
    kind: &str,
    key: &str,
    payload: &[u8],
    summaries_only: bool,
) -> laravel::Result<Option<Receipt>> {
    let stored = db::query!("SELECT id,payload,payload_sha256,receipt FROM recovery_receipts WHERE source_epoch_id = {epoch} AND kind = {kind} AND delivery_key = {key}")
        .select_one_as::<Stored>().await?;
    let Some(stored) = stored else {
        return Ok(None);
    };
    let compact = stored.receipt["compacted"] == true;
    let matches = if compact {
        stored.payload_sha256 == Sha256::digest(payload).to_vec()
    } else {
        stored.payload == payload
    };
    if matches {
        let mut body = stored.receipt;
        if compact && !body["review_required"].is_boolean() {
            body["review_required"] = json!(
                db::query!(
                    "SELECT EXISTS(SELECT 1 FROM history_page_batches p
                JOIN ingestion_batches b ON b.id=p.batch_id
                WHERE p.page_id=(SELECT page_id FROM recovery_receipts WHERE id={stored.id})
                AND b.receipt->>'review_required'='true')"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(true)
            );
        }
        return Ok(Some(Receipt { conflict: false, body }));
    }
    let now = laravel::now();
    let hash = Sha256::digest(payload).to_vec();
    let stored_payload = if summaries_only || compact {
        b"{}".as_slice()
    } else {
        payload
    };
    db::query!("INSERT INTO recovery_conflicts(receipt_id,payload,payload_sha256,received_at) VALUES ({stored.id},{stored_payload},{hash},{now})
        ON CONFLICT(receipt_id,payload_sha256) DO NOTHING").insert().await?;
    Ok(Some(Receipt {
        conflict: true,
        body: json!({"custody":false,"error":"delivery_key_reused","delivery_key":key}),
    }))
}

#[allow(clippy::too_many_arguments)]
async fn save(
    source: i64,
    epoch: i64,
    kind: &str,
    key: &str,
    payload: &[u8],
    receipt: &Value,
    page: Option<i64>,
    event: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    let hash = Sha256::digest(payload).to_vec();
    let cursor = serde_json::to_vec(&json!({"cursor_after":receipt["cursor_after"]}))?;
    let stored_payload = if receipt["compacted"] == true {
        cursor.as_slice()
    } else {
        payload
    };
    db::query!("INSERT INTO recovery_receipts(source_id,source_epoch_id,kind,delivery_key,payload,payload_sha256,receipt,page_id,capture_event_id,received_at)
        VALUES ({source},{epoch},{kind},{key},{stored_payload},{hash},{receipt},{page},{event},{now})").insert().await?;
    Ok(())
}
