use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    #[default]
    include_consumed: bool,
    #[validate(min_value(1))]
    after: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', p.id, 'lot_id', p.lot_id, 'chamber_id', p.chamber_id,
        'quantity', p.quantity::text, 'unit', l.unit, 'parent_id', p.parent_id, 'command_id', p.command_id,
        'occurred_on', COALESCE(e.starts_on,cmd.occurred_on), 'consumed_by', x.command_id, 'finished', c.kind = 'terminal',
        'fact_basis',CASE WHEN origin.payload->>'operation'='position_confirmation' THEN 'position_confirmation' ELSE 'declared_movement' END)
        FROM lot_portions p JOIN lots l ON l.id = p.lot_id JOIN chambers c ON c.id = p.chamber_id
        JOIN production_commands cmd ON cmd.id = p.command_id LEFT JOIN portion_consumptions x ON x.portion_id = p.id
        LEFT JOIN effective_portions e ON e.id=p.id
        LEFT JOIN movement_revisions r ON r.command_id=p.command_id
        LEFT JOIN production_commands origin ON origin.id=COALESCE(r.movement_id,p.command_id)
        WHERE p.lot_id = {lot.id} AND ({filters.include_consumed} OR x.portion_id IS NULL)
            AND ({filters.after}::bigint IS NULL OR p.id > {filters.after}) ORDER BY p.id LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next = more.then(|| data.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(Json(json!({"data": data, "next_after": next})))
}
