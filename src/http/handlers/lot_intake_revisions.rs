use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;
use serde_json::Value;

use crate::actions::lot_intake_revisions::{self, Patch};
use crate::models::{ApiToken, Lot, ProductionPolicy};

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateIntake {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    received_on: Sometimes<Date>,
    #[validate(min_value(1))]
    destination_id: Sometimes<i64>,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(999))]
    descendants: Vec<crate::actions::movement_revisions::Descendant>,
    reviewed_changes: Option<Value>,
}

pub async fn update(
    _: Authenticated<ApiToken>,
    lot: Lot,
    Valid(input): Valid<UpdateIntake>,
) -> laravel::Result<Json<Value>> {
    lot_intake_revisions::patch(
        lot.id,
        super::UNATTRIBUTED,
        Patch {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            received_on: input.received_on,
            destination_id: input.destination_id,
            reason: input.reason,
            descendants: input.descendants,
            reviewed_changes: input.reviewed_changes,
        },
    )
    .await
    .map(super::record)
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
    lot_intake_revisions::history(lot.id, filters.before.map(i64::from), filters.limit)
        .await
        .map(super::record)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((lot, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_intake_revisions::snapshot(lot, revision).await.map(super::record)
}
