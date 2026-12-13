use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Sensor};

#[laravel::query]
pub struct Filters {
    from: Option<Timestamp>,
    to: Option<Timestamp>,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let now = laravel::now().timestamp();
    let to = filters.to.unwrap_or(now);
    let from = filters.from.unwrap_or(to.checked_sub(24.hours())?);
    if from >= to || to > now || to.as_nanosecond() - from.as_nanosecond() > 31 * 24 * 3600 * 1_000_000_000i128 {
        return Err(laravel::abort(422));
    }
    let data = db::query!(
        "SELECT (to_jsonb(w)-'value_sum'-'mean'-'minimum'-'maximum') || jsonb_build_object(
        'mean',w.mean::text,'minimum',w.minimum::text,'maximum',w.maximum::text,
        'time_basis',CASE WHEN lane='ha_statistics' THEN 'time_weighted' ELSE 'observed_at' END)
        FROM sensor_historical_windows w WHERE sensor_id={sensor.id} AND starts_at < {to}
        AND starts_at > {from}::timestamptz - interval '5 minutes'
        ORDER BY starts_at,id"
    )
    .select_as::<Value>()
    .await?;
    Ok(Json(json!({"data":data,"from":from,"to":to,"interval_seconds":300,
        "policy":crate::actions::reading_windows::POLICY,"time_basis":"per_window","empty_windows":"missing",
        "fallback_policy":crate::actions::native_statistics::POLICY})))
}
