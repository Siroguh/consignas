use crate::actions::manual_setpoints::{self, Withdrawal};
use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreWithdrawal {
    command_id: Uuid,
    #[validate(min_value(0))]
    expected_revision: i64,
    #[validate(min_value(1))]
    manual_id: i64,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<StoreWithdrawal>,
) -> laravel::Result<Json<Value>> {
    manual_setpoints::withdraw(
        chamber.id,
        token.actor_id,
        &Withdrawal {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            manual_id: input.manual_id,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}
