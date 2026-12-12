use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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

pub async fn event(source: i64, payload: &[u8]) -> laravel::Result<Value> {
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
        let sensor = match &event.entity_key { Some(entity) => Some(sensor(source,entity).await?), None => None };
        let now = laravel::now();
        let hash=Sha256::digest(payload).to_vec();
        let id = db::query!("INSERT INTO capture_events(source_id,source_epoch_id,sensor_id,event_key,kind,reported_at,received_at,details,payload_sha256)
            VALUES ({source},{epoch},{sensor},{event.event_key},{event.kind},{event.reported_at},{now},{event.details},{hash}) ON CONFLICT (source_epoch_id,event_key) DO NOTHING RETURNING id")
            .scalar::<i64>().await?;
        let id=match id {
            Some(id)=>id,
            None=>db::query!("SELECT id FROM capture_events WHERE source_epoch_id={epoch} AND event_key={event.event_key} AND payload_sha256={hash}").scalar::<i64>().await?.or_abort(409)?,
        };
        let receipt = json!({"protocol_version":"1","source_id":source,"epoch_key":event.epoch_key,"kind":"capture_event",
            "delivery_key":event.event_key,"custody":true,"payload_sha256":hex::encode(Sha256::digest(payload)),"capture_event_id":id});
        Ok(receipt)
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
