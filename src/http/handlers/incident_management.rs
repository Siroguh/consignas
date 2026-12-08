use crate::actions::incidents;
use crate::http::commands;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use laravel::validation::ValidRequest;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateStatus {
    #[validate(one_of("open", "following", "closed"))]
    pub status: String,
    #[validate(min_value(1))]
    pub responsible_actor_id: Sometimes<Option<i64>>,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    input: ValidRequest<UpdateStatus>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::manage(
        id,
        token.actor_id,
        commands::key(&request, None)?,
        commands::revision(&request)?,
        &input.status,
        input.responsible_actor_id.present().copied(),
    )
    .await
    .map(Json)
}
