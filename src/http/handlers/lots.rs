use laravel::db;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::actions::lot_intakes::{self, Reception};
use crate::actions::{lot_revisions, movement_replay, movement_revisions::ReferenceChoice};
use crate::models::{ApiToken, Lot, ProductionPolicy};

#[laravel::query]
pub struct Filters {
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    per_page: u64,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<Lot>>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    Ok(Json(
        Lot::query().order_by(Lot::id.asc()).paginate(filters.per_page).await?,
    ))
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, lot: Lot) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let remaining = db::query!("SELECT COALESCE(sum(p.quantity), 0)::text FROM lot_portions p JOIN chambers c ON c.id = p.chamber_id
        WHERE p.lot_id = {lot.id} AND c.kind <> 'terminal' AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id = p.id)")
        .scalar::<String>().await?.or_abort(500)?;
    Ok(Json(
        json!({"data": lot, "unfinished_quantity": remaining, "finished": remaining == "0",
            "route_revision": movement_replay::route_revision(lot.id).await?,
            "intake": lot_intakes::snapshot(lot.id).await?,"history_knowledge":crate::actions::lot_history::show(lot.id).await?}),
    ))
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreLot {
    command_id: Uuid,
    #[validate(required, max_length(255))]
    code: String,
    created_on: Option<Date>,
    #[validate(one_of("pieces"))]
    unit: Option<String>,
    quantity: String,
    #[validate(min_value(1))]
    chamber_id: Option<i64>,
    #[validate(min_value(1))]
    destination_id: i64,
    occurred_on: Date,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Valid(input): Valid<StoreLot>,
) -> laravel::Result<Json<Value>> {
    lot_intakes::receive(
        token.actor_id,
        &Reception {
            command_id: input.command_id,
            code: input.code,
            created_on: input.created_on,
            unit: input.unit,
            quantity: input.quantity,
            chamber_id: input.chamber_id,
            destination_id: input.destination_id,
            occurred_on: input.occurred_on,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateLot {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    #[validate(required, max_length(255))]
    code: Sometimes<String>,
    created_on: Sometimes<Date>,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    reference_choices: Vec<ReferenceChoice>,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Valid(input): Valid<UpdateLot>,
) -> laravel::Result<Json<Value>> {
    lot_revisions::patch(
        lot.id,
        token.actor_id,
        lot_revisions::Patch {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            code: input.code,
            created_on: input.created_on,
            reason: input.reason,
            reference_choices: input.reference_choices,
        },
    )
    .await
    .map(Json)
}
