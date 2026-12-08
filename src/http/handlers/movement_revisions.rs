use crate::actions::movement_revisions::{self, Correction, Descendant, ReferenceChoice};
use crate::models::{ApiToken, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use serde_json::{Value, json};

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreRevision {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: Option<i64>,
    #[validate(one_of("corrected", "cancelled"))]
    status: String,
    #[validate(min_value(1))]
    destination_id: Option<i64>,
    quantity: Option<String>,
    occurred_on: Date,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    reference_choices: Vec<ReferenceChoice>,
    #[serde(default)]
    #[validate(max_items(999))]
    descendants: Vec<Descendant>,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Params(movement): Params<i64>,
    Valid(input): Valid<StoreRevision>,
) -> laravel::Result<Json<Value>> {
    movement_revisions::publish(
        movement,
        token.actor_id,
        &Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            status: input.status,
            destination_id: input.destination_id,
            quantity: input.quantity,
            occurred_on: input.occurred_on,
            reason: input.reason,
            reference_choices: input.reference_choices,
            descendants: input.descendants,
        },
    )
    .await
    .map(Json)
}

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
    Params(movement): Params<i64>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    db::query!("SELECT id FROM production_commands WHERE id = {movement} AND kind = 'move' AND sealed_at IS NOT NULL")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!("SELECT to_jsonb(r) || jsonb_build_object('quantity',r.quantity::text,'actor_id',c.actor_id,
        'recorded_at',c.recorded_at,'reason',c.reason,'receipt',c.receipt) FROM movement_revisions r JOIN production_commands c ON c.id = r.command_id
        WHERE r.movement_id = {movement} AND ({filters.before}::integer IS NULL OR r.revision < {filters.before})
        ORDER BY r.revision DESC LIMIT {take}").select_as::<Value>().await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(Json(json!({"data":data,"next_before":next})))
}
