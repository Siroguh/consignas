use crate::actions::movement_revisions::{self, Descendant, Patch, ReferenceChoice};
use crate::models::{ApiToken, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;
use serde_json::Value;

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(movement): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let data = db::query!("SELECT jsonb_build_object('data',to_jsonb(m) || jsonb_build_object(
        'quantity',m.quantity::text,'source_chamber_id',p.chamber_id,'input_quantity',p.quantity::text,
        'lot_code',l.code,'lot_created_on',l.created_on,'actor_id',c.actor_id,'reason',c.reason,
        'recorded_at',c.recorded_at,'receipt',c.receipt,
        'fact_basis',(SELECT CASE WHEN payload->>'operation'='position_confirmation' THEN 'position_confirmation' ELSE 'declared_movement' END FROM production_commands WHERE id=m.movement_id),
        'managed_intake',EXISTS(SELECT 1 FROM lot_intake_transfers t WHERE t.command_id = m.movement_id),
        'outputs',(SELECT jsonb_agg(to_jsonb(o) || jsonb_build_object('quantity',o.quantity::text,
            'branch',CASE WHEN m.status = 'cancelled' THEN 'restored' WHEN o.chamber_id = m.destination_id THEN 'moved' ELSE 'remainder' END)
            ORDER BY o.id) FROM lot_portions o WHERE o.command_id = m.command_id)),
        'route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id = m.lot_id)
            + (SELECT count(*) FROM lot_revisions WHERE lot_id = m.lot_id))
        FROM effective_movements m JOIN lot_portions p ON p.id = m.input_portion_id
        JOIN effective_lots l ON l.id = m.lot_id JOIN production_commands c ON c.id = m.command_id
        WHERE m.movement_id = {movement} AND c.sealed_at IS NOT NULL")
        .scalar::<Value>().await?.or_abort(404)?;
    Ok(Json(data))
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct UpdateMovement {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    #[validate(one_of("corrected", "cancelled"))]
    status: Sometimes<String>,
    #[validate(min_value(1))]
    destination_id: Sometimes<Option<i64>>,
    quantity: Sometimes<Option<String>>,
    occurred_on: Sometimes<Date>,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(1000))]
    reference_choices: Vec<ReferenceChoice>,
    #[serde(default)]
    #[validate(max_items(999))]
    descendants: Vec<Descendant>,
    reviewed_changes: Option<Value>,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params(movement): Params<i64>,
    Valid(input): Valid<UpdateMovement>,
) -> laravel::Result<Json<Value>> {
    movement_revisions::patch(
        movement,
        token.actor_id,
        Patch {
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
            reviewed_changes: input.reviewed_changes,
        },
    )
    .await
    .map(Json)
}
