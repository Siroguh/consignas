use crate::actions::production::{self, Movement};
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreMovement {
    command_id: Uuid,
    quantity: String,
    #[validate(min_value(1))]
    destination_id: i64,
    occurred_on: Date,
    #[validate(min_value(1))]
    next_reference_lot_id: Option<i64>,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Params(portion): Params<i64>,
    Valid(input): Valid<StoreMovement>,
) -> laravel::Result<Json<Value>> {
    production::move_portion(
        portion,
        token.actor_id,
        &Movement {
            command_id: input.command_id,
            quantity: input.quantity,
            destination_id: input.destination_id,
            occurred_on: input.occurred_on,
            next_reference_lot_id: input.next_reference_lot_id,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}
