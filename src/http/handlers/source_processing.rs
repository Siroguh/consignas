use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Source};

pub async fn show(Authenticated(token): Authenticated<ApiToken>, source: Source) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let status = db::query!(
        "SELECT jsonb_build_object(
            'five_minute_sensors',COALESCE((SELECT jsonb_agg(row) FROM (
                SELECT w.sensor_id,count(*) AS window_count,min(w.starts_at) AS first_window,
                    count(*) FILTER(WHERE w.lane='ha_statistics') AS native_statistics,
                    max(w.starts_at) AS last_window,max(w.generated_at) AS last_received_summary
                FROM sensor_historical_windows w
                WHERE w.source_id={source.id} GROUP BY w.sensor_id ORDER BY w.sensor_id) row),'[]'::jsonb),
            'last_capture_event', (SELECT to_jsonb(e) FROM capture_events e WHERE e.source_id = {source.id} ORDER BY id DESC LIMIT 1))"
    ).scalar::<Value>().await?.or_abort(500)?;
    Ok(Json(json!({"source_id": source.id, "status": status})))
}
