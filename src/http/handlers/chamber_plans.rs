use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::actions::chamber_plans;
use crate::models::{ApiToken, Chamber, PlanPolicy};

#[laravel::query]
pub struct Filters {
    on: Option<String>,
    at: Option<String>,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    if filters.on.is_some() && filters.at.is_some() {
        return Err(laravel::abort(400));
    }
    let at = if let Some(at) = filters.at {
        at.parse::<laravel::time::Timestamp>()
            .map_err(|_| laravel::abort(400))?
    } else if let Some(on) = filters.on {
        chamber_plans::instant(on.parse::<Date>().map_err(|_| laravel::abort(400))?)?
    } else {
        laravel::now().timestamp()
    };
    let assignment = chamber_plans::resolve_at(chamber.id, None, at).await?;
    let plan = crate::models::Plan::query()
        .filter(crate::models::Plan::chamber_id.eq(chamber.id))
        .first()
        .await?;
    let version = if let Some(version) = assignment.plan_version_id {
        let owner = laravel::db::query!("SELECT plan_id FROM plan_versions WHERE id={version}")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        Some(crate::actions::plans::snapshot(owner, version).await?)
    } else {
        None
    };
    Ok(Json(
        json!({"chamber_id":chamber.id,"plan":plan,"current_version":version,"assignment":assignment,"at":at,"status":if assignment.plan_version_id.is_some(){"assigned"}else{"unassigned"}}),
    ))
}

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StorePlan {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    source_plan_id: Option<i64>,
    #[validate(max_length(255))]
    title: Option<String>,
    #[validate(min_items(1), max_items(1000))]
    steps: Option<Vec<crate::actions::plans::Step>>,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<StorePlan>,
) -> laravel::Result<Json<Value>> {
    match (input.source_plan_id, input.title, input.steps) {
        (Some(source), None, None) => {
            crate::actions::plans::copy_to_chamber(chamber.id, source, token.actor_id, input.command_id, &input.reason)
                .await
                .map(Json)
        }
        (None, Some(title), Some(steps)) => crate::actions::plans::create_for_chamber(
            chamber.id,
            token.actor_id,
            &crate::actions::plans::Publication {
                command_id: input.command_id,
                expected_revision: 0,
                title,
                reason: input.reason,
                steps,
            },
        )
        .await
        .map(Json),
        _ => {
            laravel::validation::invalid!(source_plan_id => "Choose either a source plan or a complete new definition (title and steps).")
        }
    }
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
