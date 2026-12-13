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

pub async fn store(_: Authenticated<ApiToken>, Valid(input): Valid<StorePlan>) -> laravel::Result<Json<Plan>> {
    plans::register(
        super::UNATTRIBUTED,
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

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct RenameTemplate {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn update(
    _: Authenticated<ApiToken>,
    plan: Plan,
    Valid(input): Valid<RenameTemplate>,
) -> laravel::Result<Json<Value>> {
    plans::rename_template(
        plan.id,
        super::UNATTRIBUTED,
        input.command_id,
        input.expected_revision,
        &input.name,
        &input.reason,
    )
    .await
    .map(super::record)
}
