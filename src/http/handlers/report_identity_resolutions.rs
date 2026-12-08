use crate::actions::report_identity_resolutions::{self, Resolution};
use crate::models::{ApiToken, CataloguePolicy, Sensor};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreResolution {
    command_id: Uuid,
    left_reading_id: i64,
    right_reading_id: i64,
    expected_revision: i32,
    expected_left_variant_count: i64,
    expected_right_variant_count: i64,
    decision: String,
    canonical_reading_id: Option<i64>,
    reason: String,
    evidence: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Valid(input): Valid<StoreResolution>,
) -> laravel::Result<Json<Value>> {
    report_identity_resolutions::publish(
        sensor.id,
        token.actor_id,
        &Resolution {
            command_id: input.command_id,
            left_reading_id: input.left_reading_id,
            right_reading_id: input.right_reading_id,
            expected_revision: input.expected_revision,
            expected_left_variant_count: input.expected_left_variant_count,
            expected_right_variant_count: input.expected_right_variant_count,
            decision: input.decision,
            canonical_reading_id: input.canonical_reading_id,
            reason: input.reason,
            evidence: input.evidence,
        },
    )
    .await
    .map(Json)
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    reading_id: Option<i64>,
    #[validate(min_value(1))]
    before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    report_identity_resolutions::history(sensor.id, filters.reading_id, filters.before, filters.limit)
        .await
        .map(Json)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(resolution): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    report_identity_resolutions::show(resolution).await.map(Json)
}
