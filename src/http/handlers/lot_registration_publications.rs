use crate::{
    actions::lot_registrations,
    models::{ApiToken, ProductionPolicy},
};
use laravel::{prelude::*, str::Uuid};
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Store {
    command_id: Uuid,
    #[validate(min_value(1))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Valid(input): Valid<Store>,
) -> laravel::Result<Json<Value>> {
    lot_registrations::publish(
        id,
        token.actor_id,
        input.command_id,
        input.expected_revision,
        &input.reason,
    )
    .await
    .map(Json)
}
