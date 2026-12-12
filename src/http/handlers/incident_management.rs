use crate::actions::incidents;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateStatus {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    expected_revision: i32,
    #[validate(one_of("open", "following", "closed"))]
    pub status: String,
    #[validate(min_value(1))]
    pub responsible_actor_id: Sometimes<Option<i64>>,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateStatus>,
) -> laravel::Result<Json<Value>> {
    incidents::manage(
        id,
        token.actor_id,
        input.command_id,
        input.expected_revision,
        &input.status,
        input.responsible_actor_id.present().copied(),
    )
    .await
    .map(Json)
}
