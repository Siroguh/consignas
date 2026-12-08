use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::actions::{chamber_plans, plan_stages};
use crate::models::{ApiToken, Chamber, PlanPolicy};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    revision: i32,
    created_on: Date,
    on: Date,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    if filters.created_on.year() < 1 || filters.on < filters.created_on {
        return Err(laravel::abort(400));
    }
    let assignment = chamber_plans::resolve(chamber.id, Some(filters.revision), filters.on).await?;
    let stage = match assignment.plan_version_id {
        Some(version) => Some(plan_stages::resolve(version, filters.created_on, filters.on).await?),
        None => None,
    };
    let day_end = filters.on.checked_add(1.day()).map_err(|_| laravel::abort(422))?;
    let assignment_boundary_at = assignment
        .next_assignment_boundary
        .map(plan_stages::midnight)
        .transpose()?;
    Ok(Json(
        json!({"chamber_id": chamber.id, "basis": "natural_setpoint_preview", "on": filters.on,
        "created_on": filters.created_on, "calendar_policy": plan_stages::CALENDAR_POLICY,
        "timezone": plan_stages::TIMEZONE, "origin_day": 1,
        "day_starts_at": plan_stages::midnight(filters.on)?, "day_ends_at": plan_stages::midnight(day_end)?,
        "status": if stage.is_some() { "assigned" } else { "unassigned" }, "assignment": assignment,
        "next_assignment_boundary_at": assignment_boundary_at, "natural_stage": stage}),
    ))
}
