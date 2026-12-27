use crate::models::{ApiToken, Lot, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(0))]
    before_command: Option<i64>,
    #[validate(min_value(0))]
    before_setpoint: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    lot: Lot,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut operations = db::query!("SELECT jsonb_build_object('id',c.id,'command_id',c.command_id,'kind',CASE WHEN c.payload->>'operation'='position_confirmation' THEN 'position_confirmation' ELSE c.kind END,
        'occurred_on',c.occurred_on,'recorded_at',c.recorded_at,'reason',c.reason,'payload',c.payload,'receipt',c.receipt,
        'latest_movement_revision',(SELECT to_jsonb(r) || jsonb_build_object('quantity',r.quantity::text) FROM movement_revisions r
            WHERE r.movement_id = c.id ORDER BY revision DESC LIMIT 1))
        FROM production_commands c WHERE c.sealed_at IS NOT NULL AND ({filters.before_command}::bigint IS NULL OR c.id < {filters.before_command})
        AND (EXISTS(SELECT 1 FROM lot_portions p WHERE p.command_id = c.id AND p.lot_id = {lot.id})
            OR (c.kind='distribute' AND (c.receipt->>'lot_id')::bigint={lot.id})
            OR EXISTS(SELECT 1 FROM lot_revisions r WHERE r.command_id = c.id AND r.lot_id = {lot.id})
            OR EXISTS(SELECT 1 FROM lot_history_revisions r WHERE r.command_id=c.id AND r.lot_id={lot.id})
            OR EXISTS(SELECT 1 FROM lot_registration_publications r WHERE r.command_id=c.id AND r.lot_id={lot.id})
            OR EXISTS(SELECT 1 FROM chamber_setpoint_history h JOIN chamber_setpoint_lots l ON l.history_id = h.id WHERE h.command_id = c.id AND l.lot_id = {lot.id}))
        ORDER BY c.id DESC LIMIT {take}").select_as::<Value>().await?;
    let mut setpoints = db::query!("SELECT to_jsonb(h) || jsonb_build_object('quantity_present',l.quantity::text,'lot_revision_id',l.lot_revision_id) FROM effective_setpoint_history h
        LEFT JOIN chamber_setpoint_lots l ON l.history_id = h.id AND l.lot_id = {lot.id}
        WHERE ({filters.before_setpoint}::bigint IS NULL OR (h.effective_at,h.id) <
            (SELECT effective_at,id FROM chamber_setpoint_history WHERE id={filters.before_setpoint})) AND (
            l.lot_id IS NOT NULL OR (h.snapshot->>'reference_lot_id')::bigint = {lot.id}
            OR EXISTS(SELECT 1 FROM portion_consumptions x JOIN lot_portions p ON p.id = x.portion_id WHERE x.command_id = h.command_id AND p.lot_id = {lot.id})
            OR EXISTS(SELECT 1 FROM production_commands d WHERE d.id=h.command_id AND d.kind='distribute' AND (d.receipt->>'lot_id')::bigint={lot.id}))
        ORDER BY h.effective_at DESC,h.id DESC LIMIT {take}").select_as::<Value>().await?;
    let next_command = cursor(&mut operations, filters.limit);
    let next_setpoint = cursor(&mut setpoints, filters.limit);
    Ok(super::record(
        json!({"lot":lot,"operations":operations,"setpoints":setpoints,"next_before_command":next_command,
        "next_before_setpoint":next_setpoint,"movement_time_precision":"day","setpoint_basis":"effective_setpoint"}),
    ))
}

fn cursor(rows: &mut Vec<Value>, limit: u32) -> Option<i64> {
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    more.then(|| rows.last().and_then(|row| row["id"].as_i64())).flatten()
}
