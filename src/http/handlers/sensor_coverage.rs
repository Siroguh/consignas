use crate::actions::sensor_coverage::{self, Coverage};
use crate::models::{ApiToken, CataloguePolicy, Sensor};
use laravel::prelude::*;
use laravel::time::Timestamp;

#[laravel::query]
pub struct Filters {
    from: Timestamp,
    to: Timestamp,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Coverage>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    sensor_coverage::calculate(&sensor, filters.from, filters.to)
        .await
        .map(Json)
}
