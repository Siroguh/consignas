use laravel::db;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::actions::plans::{self, Registration};
use crate::models::{ApiToken, Plan, PlanPolicy};

#[laravel::query]
pub struct Filters {
    #[default]
    include_archived: bool,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    per_page: u64,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<Plan>>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let mut plans = Plan::query().order_by(Plan::id.asc());
    if !filters.include_archived {
        plans = plans.filter(Plan::archived_at.is_null());
    }
    Ok(Json(plans.paginate(filters.per_page).await?))
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, plan: Plan) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let revision =
        db::query!("SELECT max(revision) FROM plan_versions WHERE plan_id = {plan.id} AND published_at IS NOT NULL")
            .scalar::<Option<i32>>()
            .await?
            .flatten()
            .unwrap_or(0);
    let version = db::query!("SELECT id FROM plan_versions WHERE plan_id={plan.id} AND revision={revision}")
        .scalar::<i64>()
        .await?;
    let current = if let Some(id) = version {
        Some(plans::snapshot(plan.id, id).await?)
    } else {
        None
    };
    Ok(Json(
        json!({"data": plan, "current_revision": revision, "current_version":current}),
    ))
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    plan: Plan,
    Valid(input): Valid<super::plan_versions::UpdateVersion>,
) -> laravel::Result<Json<Value>> {
    let expected_edit = input.expected_edit_revision;
    let expected_editable = input.expected_editable;
    plans::edit_checked(
        plan.id,
        input.expected_revision,
        token.actor_id,
        expected_edit,
        &input.publication(),
        true,
        expected_editable,
    )
    .await
    .map(Json)
}

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StorePlan {
    command_id: Uuid,
    #[validate(required, max_length(100))]
    code: String,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Valid(input): Valid<StorePlan>,
) -> laravel::Result<Json<Plan>> {
    plans::register(
        token.actor_id,
        &Registration {
            command_id: input.command_id,
            code: input.code,
            name: input.name,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}
