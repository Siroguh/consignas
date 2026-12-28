use crate::actions::setpoint_confirmations::{self, Confirmation};
use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::{prelude::*, str::Uuid, time::civil::Date};
use serde_json::Value;

#[laravel::query]
pub struct Preview {
    applied_on: Date,
}

pub async fn create(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(query): Query<Preview>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    setpoint_confirmations::preview(chamber.id, query.applied_on)
        .await
        .map(Json)
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Store {
    command_id: Uuid,
    #[validate(min_value(0))]
    expected_revision: i64,
    #[validate(min_value(1))]
    step_id: i64,
    applied_on: Date,
}

pub async fn store(
    _: Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<Store>,
) -> laravel::Result<Json<Value>> {
    setpoint_confirmations::confirm(
        chamber.id,
        super::UNATTRIBUTED,
        Confirmation {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            step_id: input.step_id,
            applied_on: input.applied_on,
        },
    )
    .await
    .map(Json)
}
