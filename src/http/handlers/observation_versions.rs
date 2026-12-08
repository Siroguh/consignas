use crate::actions::observation_versions::{self, Correction, Interpretation};
use crate::models::{ApiToken, CataloguePolicy};
use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreCorrection {
    command_id: Uuid,
    expected_revision: i32,
    reason: String,
    interpretation: Interpretation,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Params(variant): Params<i64>,
    Valid(input): Valid<StoreCorrection>,
) -> laravel::Result<Json<Value>> {
    observation_versions::publish(
        variant,
        token.actor_id,
        &Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            reason: input.reason,
            interpretation: input.interpretation,
        },
    )
    .await
    .map(Json)
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i32>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Params(variant): Params<i64>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    observation_versions::history(variant, filters.before, filters.limit)
        .await
        .map(Json)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((variant, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let id = db::query!("SELECT id FROM observation_versions WHERE variant_id = {variant} AND revision = {revision}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    observation_versions::show(id).await.map(Json)
}
