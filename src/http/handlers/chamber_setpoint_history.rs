use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i64>,
    #[default = 50]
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
    let mut data = db::query!(
        "SELECT to_jsonb(h) FROM effective_setpoint_history h WHERE chamber_id = {chamber.id}
        AND ({filters.before}::bigint IS NULL OR (h.effective_at,h.revision) < (SELECT effective_at,revision
            FROM chamber_setpoint_history WHERE chamber_id={chamber.id} AND revision={filters.before}))
        ORDER BY h.effective_at DESC,h.revision DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(super::record(json!({"data": data, "next_before": next})))
}
