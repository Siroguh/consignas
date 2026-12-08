use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::actions::chamber_plans;
use crate::models::{ApiToken, Chamber, PlanPolicy};

#[laravel::query]
pub struct Filters {
    on: Date,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    resolved(chamber.id, None, filters.on).await.map(Json)
}

pub(super) async fn resolved(chamber: i64, revision: Option<i32>, on: Date) -> laravel::Result<Value> {
    let assignment = chamber_plans::resolve(chamber, revision, on).await?;
    let status = if assignment.plan_version_id.is_some() {
        "assigned"
    } else {
        "unassigned"
    };
    Ok(json!({"chamber_id": chamber, "on": on, "status": status,
        "calendar_policy": "production-days-v1", "timezone": "Europe/Madrid", "origin_day": 1,
        "assignment": assignment}))
}
