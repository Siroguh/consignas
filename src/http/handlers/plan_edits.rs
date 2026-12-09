use crate::models::{ApiToken, Plan, PlanPolicy};
use laravel::{db, prelude::*};
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i64>,
    #[default = 20]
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
    let mut data=db::query!("SELECT jsonb_build_object('id',id,'plan_id',plan_id,'actor_id',actor_id,'recorded_at',recorded_at,'reason',reason,'before_content',before_content,'receipt',receipt)
        FROM plan_edits WHERE plan_id={plan.id} AND ({filters.before}::bigint IS NULL OR id<{filters.before}) ORDER BY id DESC LIMIT {take}").select_as::<Value>().await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next = more.then(|| data.last().and_then(|v| v["id"].as_i64())).flatten();
    Ok(Json(json!({"data":data,"next_before":next})))
}
