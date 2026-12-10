use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

pub async fn show(Authenticated(token): Authenticated<ApiToken>, lot: Lot) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let route = db::query!("SELECT jsonb_build_object('lot_id', {lot.id}::bigint,
        'route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id = {lot.id})
            + (SELECT count(*) FROM lot_revisions WHERE lot_id = {lot.id}),
        'lot_revision',(SELECT revision FROM effective_lots WHERE id = {lot.id}),
        'movement_count',(SELECT count(*) FROM effective_movements WHERE lot_id = {lot.id}),
        'movements',COALESCE((SELECT jsonb_agg(to_jsonb(m) || jsonb_build_object('quantity',m.quantity::text,
            'fact_basis',(SELECT CASE WHEN payload->>'operation'='position_confirmation' THEN 'position_confirmation' ELSE 'declared_movement' END FROM production_commands WHERE id=m.movement_id),
            'outputs',(SELECT jsonb_agg(jsonb_build_object('id',p.id,'chamber_id',p.chamber_id,'quantity',p.quantity::text,
                'branch',CASE WHEN m.status = 'cancelled' THEN 'restored' WHEN p.chamber_id = m.destination_id THEN 'moved' ELSE 'remainder' END)
                ORDER BY p.id) FROM lot_portions p WHERE p.command_id = m.command_id)) ORDER BY m.movement_id)
            FROM (SELECT * FROM effective_movements WHERE lot_id = {lot.id} ORDER BY movement_id LIMIT 1000) m),'[]'::jsonb))")
        .scalar::<Value>().await?.or_abort(404)?;
    if route["movement_count"].as_i64().is_some_and(|count| count > 1000) {
        return Err(laravel::abort(422));
    }
    let mut route = route;
    route["history_knowledge"] = crate::actions::lot_history::show(lot.id).await?;
    Ok(Json(route))
}
