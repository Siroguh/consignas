use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::Value;

use crate::models::{ApiToken, PlanPolicy};

#[laravel::query]
pub struct Filters {
    on: Date,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((chamber, revision)): Params<(i64, i32)>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    super::chamber_plans::resolved(chamber, Some(revision), filters.on)
        .await
        .map(Json)
}
