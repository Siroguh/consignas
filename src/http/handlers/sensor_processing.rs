use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Sensor};

pub async fn show(Authenticated(token): Authenticated<ApiToken>, sensor: Sensor) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let status = db::query!(
        "SELECT jsonb_build_object('five_minute_windows',count(*),'last_window',max(starts_at),
        'native_statistics',count(*) FILTER(WHERE lane='ha_statistics'))
        FROM sensor_historical_windows WHERE sensor_id={sensor.id}"
    )
    .scalar::<Value>()
    .await?
    .or_abort(500)?;
    Ok(Json(json!({"sensor_id": sensor.id, "status": status})))
}
