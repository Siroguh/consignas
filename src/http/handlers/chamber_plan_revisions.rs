use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::{Value, json};

use crate::actions::chamber_plans::{self, Interval, Revision};
use crate::models::{ApiToken, Chamber, PlanPolicy};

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
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', id, 'chamber_id', chamber_id, 'revision', revision, 'previous_id', previous_id,
            'actor_id', actor_id, 'recorded_at', recorded_at, 'reason', reason, 'interval_count', interval_count)
         FROM chamber_plan_revisions WHERE chamber_id = {chamber.id} AND sealed_at IS NOT NULL
            AND ({filters.before}::integer IS NULL OR revision < {filters.before}) ORDER BY revision DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_before = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(Json(json!({"data": data, "next_before": next_before})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((chamber, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    chamber_plans::snapshot(chamber, revision).await.map(Json)
}

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreRevision {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
    #[validate(max_items(1000))]
    intervals: Vec<Interval>,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<StoreRevision>,
) -> laravel::Result<Json<Value>> {
    let id = chamber_plans::publish(
        chamber.id,
        token.actor_id,
        &Revision {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            reason: input.reason,
            intervals: input.intervals,
        },
    )
    .await?;
    let revision = db::query!("SELECT revision FROM chamber_plan_revisions WHERE id = {id}")
        .scalar::<i32>()
        .await?
        .or_abort(500)?;
    chamber_plans::snapshot(chamber.id, revision).await.map(Json)
}
