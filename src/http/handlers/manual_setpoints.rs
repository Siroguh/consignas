use crate::actions::manual_setpoints::{self, Limits, SimpleApply};
use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::ValidRequest;
use serde_json::{Value, json};

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreManual {
    pub command_id: Option<Uuid>,
    #[validate(min_value(0))]
    pub expected_revision: Option<i64>,
    #[validate(max_length(4096))]
    pub reason: Option<String>,
    pub limits: Limits,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    input: ValidRequest<StoreManual>,
) -> laravel::Result<Json<Value>> {
    let (input, request) = input.into_parts();
    manual_setpoints::apply_simple(
        chamber.id,
        token.actor_id,
        &SimpleApply {
            command_id: crate::http::commands::key(&request, input.command_id)?,
            expected_revision: input.expected_revision,
            reason: input.reason,
            limits: input.limits,
        },
    )
    .await
    .map(Json)
}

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
    crate::actions::chamber_control::current(chamber.id).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT to_jsonb(m) || jsonb_build_object('actor_id', c.actor_id, 'reason', c.reason,
        'recorded_at', c.recorded_at, 'ending', to_jsonb(e)) FROM manual_setpoints m
        JOIN production_commands c ON c.id = m.command_id LEFT JOIN manual_setpoint_endings e ON e.manual_id = m.id
        WHERE m.chamber_id = {chamber.id} AND ({filters.before}::bigint IS NULL OR m.id < {filters.before})
        ORDER BY m.id DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next = more.then(|| data.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(Json(json!({"data": data, "next_before": next})))
}
