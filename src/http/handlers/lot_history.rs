use crate::{
    actions::{lot_history, lot_registrations::Gap},
    models::{ApiToken, Lot, ProductionPolicy},
};
use laravel::{prelude::*, str::Uuid};
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Update {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    gaps: Vec<Gap>,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Valid(input): Valid<Update>,
) -> laravel::Result<Json<Value>> {
    lot_history::record(
        lot.id,
        token.actor_id,
        input.command_id,
        input.expected_revision,
        &input.gaps,
        &input.reason,
    )
    .await
    .map(Json)
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, lot: Lot) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_history::show(lot.id).await.map(Json)
}
