use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::actions::plans::{self, Publication, Step};
use crate::models::{ApiToken, Plan, PlanPolicy};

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
    plan: Plan,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', id, 'plan_id', plan_id, 'revision', revision, 'previous_id', previous_id,
            'actor_id', actor_id, 'recorded_at', recorded_at, 'published_at', published_at, 'title', title, 'reason', reason, 'step_count', step_count,
            'edit_revision',edit_revision,'used_at',used_at)
         FROM plan_versions WHERE plan_id = {plan.id} AND published_at IS NOT NULL
            AND ({filters.before}::integer IS NULL OR revision < {filters.before}) ORDER BY revision DESC LIMIT {take}"
    ).select_as::<Value>().await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_before = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(Json(json!({"data": data, "next_before": next_before})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((plan, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let id = db::query!(
        "SELECT id FROM plan_versions WHERE plan_id = {plan} AND revision = {revision} AND published_at IS NOT NULL"
    )
    .scalar::<i64>()
    .await?
    .or_abort(404)?;
    plans::snapshot(plan, id).await.map(Json)
}

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreVersion {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(0), max_value(2147483646))]
    expected_edit_revision: Option<i32>,
    #[validate(required, max_length(255))]
    title: String,
    #[validate(required, max_length(4096))]
    reason: String,
    #[validate(min_items(1), max_items(1000))]
    steps: Vec<Step>,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    plan: Plan,
    Valid(input): Valid<StoreVersion>,
) -> laravel::Result<Json<Value>> {
    let id = plans::publish_checked(
        plan.id,
        token.actor_id,
        &Publication {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            title: input.title,
            reason: input.reason,
            steps: input.steps,
        },
        input.expected_edit_revision,
    )
    .await?;
    plans::snapshot(plan.id, id).await.map(Json)
}

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateVersion {
    pub command_id: Uuid,
    #[validate(min_value(1), max_value(2147483646))]
    pub expected_revision: i32,
    #[validate(min_value(0), max_value(2147483646))]
    pub expected_edit_revision: i32,
    pub expected_editable: Option<bool>,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, max_length(4096))]
    pub reason: String,
    #[validate(min_items(1), max_items(1000))]
    pub steps: Vec<Step>,
}

impl UpdateVersion {
    pub fn publication(self) -> Publication {
        Publication {
            command_id: self.command_id,
            expected_revision: self.expected_revision,
            title: self.title,
            reason: self.reason,
            steps: self.steps,
        }
    }
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params((plan, revision)): Params<(i64, i32)>,
    Valid(input): Valid<UpdateVersion>,
) -> laravel::Result<Json<Value>> {
    let expected_edit = input.expected_edit_revision;
    let expected_editable = input.expected_editable;
    plans::edit_checked(
        plan,
        revision,
        token.actor_id,
        expected_edit,
        &input.publication(),
        false,
        expected_editable,
    )
    .await
    .map(Json)
}
