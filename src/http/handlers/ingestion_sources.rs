use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::guards::IngestionSource;

pub async fn show(Authenticated(source): Authenticated<IngestionSource>) -> laravel::Result<Json<Value>> {
    let epochs = db::query!("SELECT epoch_key FROM source_epochs WHERE source_id = {source.id} ORDER BY id")
        .select_as::<String>()
        .await?;
    let sensors = db::query!(
        "SELECT jsonb_build_object('entity_key', entity_key, 'metric', metric, 'name', name)
         FROM sensors WHERE source_id = {source.id} AND archived_at IS NULL ORDER BY entity_key"
    )
    .select_as::<Value>()
    .await?;

    let mode = crate::actions::reading_windows::mode(source.id).await?;
    let live_from = db::query!(
        "SELECT date_bin(interval '5 minutes',started_at,timestamptz '1970-01-01 00:00:00+00') + interval '5 minutes'
        FROM source_reading_storage WHERE source_id={source.id}"
    )
    .scalar::<laravel::time::Timestamp>()
    .await?;
    let storage_policy = mode.map(|mode| {
        json!({"mode":mode,"interval_seconds":300,"protocol_version":crate::actions::reading_windows::POLICY,
        "live_from":live_from,"overlap_policy":"live-window-preferred-recorder-fallback"})
    });
    let mut body = json!({
        "protocol_version": "1", "source_id": source.id,
        "epochs": epochs, "sensors": sensors,
        "max_batch_items": 500, "max_batch_bytes": 1_048_576,
    });
    if let Some(policy) = storage_policy {
        body["storage_policy"] = policy;
    }
    Ok(Json(body))
}
