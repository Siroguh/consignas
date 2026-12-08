use crate::actions::incidents::{self, Note};
use crate::http::commands;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::ValidRequest;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreIncident {
    #[validate(min_value(1))]
    pub lot_id: i64,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, max_length(10000))]
    pub description: String,
    pub occurred_on: Option<Date>,
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct EditIncident {
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, max_length(10000))]
    pub description: String,
    pub occurred_on: Option<Date>,
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    pub lot_id: Option<i64>,
    #[validate(min_value(1))]
    pub before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    pub limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    incidents::list(filters.lot_id, filters.before, filters.limit)
        .await
        .map(Json)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    incidents::show(id).await.map(Json)
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    input: ValidRequest<StoreIncident>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::create(
        input.lot_id,
        token.actor_id,
        commands::key(&request, None)?,
        &Note {
            title: input.title,
            description: input.description,
            occurred_on: input.occurred_on,
        },
    )
    .await
    .map(Json)
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    input: ValidRequest<EditIncident>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::edit(
        id,
        token.actor_id,
        commands::key(&request, None)?,
        commands::revision(&request)?,
        &Note {
            title: input.title,
            description: input.description,
            occurred_on: input.occurred_on,
        },
    )
    .await
    .map(Json)
}
