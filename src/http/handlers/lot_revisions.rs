use crate::actions::lot_revisions;
use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::prelude::*;
use serde_json::Value;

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
    lot: Lot,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_revisions::history(lot.id, filters.before.map(i64::from), filters.limit)
        .await
        .map(super::record)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((lot, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_revisions::snapshot(lot, revision).await.map(super::record)
}
