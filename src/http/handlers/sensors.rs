use laravel::db;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::actions::sensors::{self as catalogue, Change, Command, Registration};
use crate::models::{ApiToken, CataloguePolicy, Sensor};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    source_id: Option<i64>,
    #[default]
    include_archived: bool,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    per_page: u64,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<Sensor>>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let mut sensors = Sensor::query().order_by(Sensor::id.asc());
    if !filters.include_archived {
        sensors = sensors.filter(Sensor::archived_at.is_null());
    }
    if let Some(source) = filters.source_id {
        sensors = sensors.filter(Sensor::source_id.eq(source));
    }
    Ok(Json(sensors.paginate(filters.per_page).await?))
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, sensor: Sensor) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let current_revision = db::query!(
        "SELECT revision FROM sensor_mapping_revisions WHERE sensor_id = {sensor.id} AND sealed_at IS NOT NULL
         ORDER BY revision DESC LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(Json(
        json!({"data": sensor, "current_mapping_revision": current_revision}),
    ))
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreSensor {
    command_id: Uuid,
    #[validate(min_value(1))]
    source_id: i64,
    #[validate(required, starts_with("sensor."), min_length(8), max_length(255))]
    entity_key: String,
    #[validate(required, one_of("temperature", "humidity"))]
    metric: String,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Valid(input): Valid<StoreSensor>,
) -> laravel::Result<Json<Value>> {
    catalogue::register(
        token.actor_id,
        &Registration {
            command_id: input.command_id,
            source_id: input.source_id,
            entity_key: input.entity_key,
            metric: input.metric,
            name: input.name,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct RenameSensor {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Valid(input): Valid<RenameSensor>,
) -> laravel::Result<Json<Value>> {
    catalogue::change(
        sensor.id,
        token.actor_id,
        &Command {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            reason: input.reason,
        },
        Change::Rename { name: input.name },
    )
    .await
    .map(Json)
}
