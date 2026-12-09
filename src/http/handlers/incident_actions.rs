use crate::actions::incidents;
use crate::http::commands;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::ValidRequest;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreAction {
    #[validate(required, max_length(10000))]
    pub description: String,
}

#[laravel::query]
pub struct Filters {
    #[validate(one_of("current", "history"))]
    pub view: Option<String>,
    pub action_id: Option<Uuid>,
    #[validate(min_value(1))]
    pub before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    pub limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let rows = if filters.view.as_deref() == Some("current") {
        incidents::current_actions(id, filters.action_id, filters.before, filters.limit).await?
    } else if let Some(action) = filters.action_id {
        incidents::action_history(id, action, filters.before, filters.limit).await?
    } else {
        incidents::actions(id, filters.before, filters.limit).await?
    };
    Ok(Json(rows))
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    input: ValidRequest<StoreAction>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::action(
        id,
        token.actor_id,
        commands::key(&request, None)?,
        None,
        None,
        &input.description,
    )
    .await
    .map(Json)
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params((id, action)): Params<(i64, Uuid)>,
    input: ValidRequest<StoreAction>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::action(
        id,
        token.actor_id,
        commands::key(&request, None)?,
        Some(action),
        commands::revision(&request)?,
        &input.description,
    )
    .await
    .map(Json)
}
