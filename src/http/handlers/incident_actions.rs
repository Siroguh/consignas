use crate::actions::incidents;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreAction {
    command_id: laravel::str::Uuid,
    #[validate(required, max_length(10000))]
    pub description: String,
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct EditAction {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    expected_revision: i32,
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
    Valid(input): Valid<StoreAction>,
) -> laravel::Result<Json<Value>> {
    incidents::action(id, token.actor_id, input.command_id, None, &input.description)
        .await
        .map(Json)
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params((id, action)): Params<(i64, Uuid)>,
    Valid(input): Valid<EditAction>,
) -> laravel::Result<Json<Value>> {
    incidents::action(
        id,
        token.actor_id,
        input.command_id,
        Some((action, input.expected_revision)),
        &input.description,
    )
    .await
    .map(Json)
}
