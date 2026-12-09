use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Chamber};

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
    token.authorize(CataloguePolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', id, 'chamber_id', chamber_id, 'revision', revision, 'command_id', command_id,
            'actor_id', actor_id, 'recorded_at', recorded_at, 'reason', reason, 'operation', operation,
            'before', before_state, 'after', after_state)
         FROM chamber_changes WHERE chamber_id = {chamber.id} AND ({filters.before}::integer IS NULL OR revision < {filters.before})
         ORDER BY revision DESC LIMIT {take}"
    ).select_as::<Value>().await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_before = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(Json(json!({"data": data, "next_before": next_before})))
}
