use crate::actions::deviation_processing;
use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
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
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut runs = db::query!("SELECT jsonb_build_object('id',id,'chamber_id',chamber_id,'previous_id',previous_id,'generation',generation,
        'evaluated_through',evaluated_through,'recorded_at',recorded_at,'actor_id',actor_id,'policy_version',policy_version,
        'content_sha256',content_sha256,'reference_count',reference_count,'result_count',result_count,'sealed_at',sealed_at)
        FROM deviation_runs WHERE chamber_id = {chamber.id}
        AND sealed_at IS NOT NULL AND ({filters.before}::bigint IS NULL OR id < {filters.before}) ORDER BY id DESC LIMIT {take}").select_as::<Value>().await?;
    let more = runs.len() > filters.limit as usize;
    runs.truncate(filters.limit as usize);
    let next = if more {
        runs.last().and_then(|row| row["id"].as_i64())
    } else {
        None
    };
    let work = db::query!(
        "SELECT to_jsonb(w) || jsonb_build_object('pending_input_changes',w.evaluated_generation < g.generation)
        FROM deviation_work w CROSS JOIN deviation_generation g WHERE w.chamber_id = {chamber.id}"
    )
    .scalar::<Value>()
    .await?;
    Ok(Json(json!({"data":runs,"next_before":next,"processing":work})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(run): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    deviation_processing::show(run).await.map(Json)
}
