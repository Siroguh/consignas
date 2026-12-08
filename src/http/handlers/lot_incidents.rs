use crate::actions::incidents::{self, Note};
use crate::http::{
    commands,
    handlers::incidents::{EditIncident, Filters},
};
use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde_json::Value;

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    incidents::list(Some(lot.id), filters.before, filters.limit)
        .await
        .map(Json)
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    input: ValidRequest<EditIncident>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    incidents::create(
        lot.id,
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
