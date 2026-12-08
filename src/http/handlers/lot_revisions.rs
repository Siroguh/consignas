use crate::actions::lot_revisions::{self, Correction};
use crate::actions::movement_revisions::ReferenceChoice;
use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreRevision {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    #[validate(required, max_length(255))]
    code: String,
    created_on: Date,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    reference_choices: Vec<ReferenceChoice>,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Valid(input): Valid<StoreRevision>,
) -> laravel::Result<Json<Value>> {
    lot_revisions::publish(
        lot.id,
        token.actor_id,
        &Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            code: input.code,
            created_on: input.created_on,
            reason: input.reason,
            reference_choices: input.reference_choices,
        },
    )
    .await
    .map(Json)
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i32>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_revisions::history(lot.id, filters.before.map(i64::from), filters.limit)
        .await
        .map(Json)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((lot, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_revisions::snapshot(lot, revision).await.map(Json)
}
