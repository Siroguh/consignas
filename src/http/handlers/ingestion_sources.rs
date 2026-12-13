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

    Ok(Json(
        json!({"protocol_version":"1","source_id":source.id,"epochs":epochs,"sensors":sensors,
        "storage_policy":{"interval_seconds":300,"protocol_version":crate::actions::reading_windows::POLICY,
        "statistics_protocol":crate::actions::native_statistics::POLICY,
        "overlap_policy":"live-window-preferred-recorder-fallback"}}),
    ))
}
