use crate::actions::sensor_deviations::{self, Evaluation, Limits};
use crate::models::{ApiToken, CataloguePolicy, Sensor};
use laravel::prelude::*;
use laravel::time::Timestamp;

#[laravel::query]
pub struct Filters {
    from: Timestamp,
    to: Timestamp,
    #[validate(max_length(80))]
    minimum: String,
    #[validate(max_length(80))]
    maximum: String,
    #[validate(max_length(80))]
    duration_hours: Option<String>,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Evaluation>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    sensor_deviations::calculate(
        &sensor,
        filters.from,
        filters.to,
        Limits {
            minimum: filters.minimum,
            maximum: filters.maximum,
            duration_hours: filters
                .duration_hours
                .unwrap_or_else(|| sensor_deviations::DEFAULT_DURATION_HOURS.into()),
        },
    )
    .await
    .map(Json)
}
