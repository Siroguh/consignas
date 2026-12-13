use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, movement_replay, plan_stages, production, production_commands as commands};
use crate::models::Lot;

#[derive(Serialize)]
pub struct Correction {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub code: String,
    pub created_on: Date,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_quantity: Option<laravel::numeric::Decimal>,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Rename {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub code: String,
    pub reason: String,
}

pub async fn rename(lot: i64, actor: i64, input: Rename) -> laravel::Result<Value> {
    let payload = json!({"operation":"rename_lot","lot_id":lot,"input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        db::query!("SELECT id FROM lots WHERE id = {lot} FOR NO KEY UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        let before = Lot::find_or_fail(lot).await?;
        let correction = Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            code: input.code,
            created_on: before.created_on,
            initial_quantity: None,
            reason: input.reason,
        };
        let chambers =
            db::query!("SELECT DISTINCT chamber_id FROM lot_portions WHERE lot_id = {lot} ORDER BY chamber_id")
                .select_as::<i64>()
                .await?;
        let today = commands::today()?;
        for chamber in &chambers {
            control::lock(*chamber).await?;
        }
        for chamber in &chambers {
            control::sync(*chamber, today, actor, "synchronized", None).await?;
        }
        let staged = stage(actor, &correction, &payload, before).await?;
        complete(actor, &correction, staged, &chambers).await
    })
    .await
}

pub(crate) struct Staged {
    pub(super) command: i64,
    id: i64,
    before: Lot,
}

pub(crate) async fn stage(actor: i64, input: &Correction, payload: &Value, before: Lot) -> laravel::Result<Staged> {
    let lot = before.id;
    if before.revision == i32::MAX
        || before.revision != input.expected_revision
        || movement_replay::route_revision(lot).await? != input.expected_route_revision
    {
        return Err(laravel::abort(409));
    }
    let today = commands::today()?;
    let command = commands::begin(input.command_id, actor, "correct_lot", today, &input.reason, payload).await?;
    let revision = before.revision + 1;
    let id = db::query!(
        "INSERT INTO lot_revisions(lot_id,revision,previous_id,command_id,code,created_on,initial_quantity)
            VALUES ({lot},{revision},{before.revision_id},{command},{input.code},{input.created_on},{input.initial_quantity}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .or_abort(500)?;
    Ok(Staged { command, id, before })
}

pub(crate) async fn complete(
    actor: i64,
    input: &Correction,
    staged: Staged,
    chambers: &[i64],
) -> laravel::Result<Value> {
    let Staged { command, id, before } = staged;
    let lot = before.id;
    let revision = before.revision + 1;
    let today = commands::today()?;
    let mut setpoints = Vec::new();
    for chamber in chambers {
        production::reselect_automatic(*chamber, today, actor, command, "reference_replaced").await?;
        let state = control::load(*chamber).await?;
        if before.created_on != input.created_on
            && state.reference_lot_id == Some(lot)
            && let Some(manual) = state.active_manual_id
        {
            let anchor = db::query!("SELECT plan_version_id,step_id FROM manual_setpoints WHERE id = {manual}")
                .select_one_as::<ManualAnchor>()
                .await?
                .or_abort(500)?;
            let stage = plan_stages::apply(anchor.plan_version_id, input.created_on, today).await?;
            if stage.definition["id"].as_i64() != Some(anchor.step_id) {
                control::end_manual(*chamber, manual, today, actor, "stage_changed", Some(command)).await?;
            }
        }
        setpoints.push(control::sync(*chamber, today, actor, "lot_corrected", Some(command)).await?);
    }
    let current = Lot::find_or_fail(lot).await?;
    commands::seal(
        command,
        json!({"operation_id":command,"lot_id":lot,"revision_id":id,"revision":revision,
            "previous_id":before.revision_id,"before":before,"data":current,"setpoints":setpoints,
            "route_revision":movement_replay::route_revision(lot).await?}),
    )
    .await
}

pub async fn history(lot: i64, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    let take = i64::from(limit) + 1;
    let mut rows = db::query!("WITH versions AS (
        SELECT NULL::bigint AS id,l.id AS lot_id,0 AS revision,NULL::bigint AS previous_id,l.command_id,l.code,l.created_on
        FROM lots l WHERE l.id = {lot}
        UNION ALL SELECT id,lot_id,revision,previous_id,command_id,code,created_on FROM lot_revisions WHERE lot_id = {lot}
    ) SELECT to_jsonb(v) || jsonb_build_object('recorded_at',c.recorded_at,'reason',c.reason,
        'unit',l.unit,'initial_quantity',COALESCE((SELECT initial_quantity FROM lot_revisions q WHERE q.lot_id=v.lot_id
            AND q.revision<=v.revision AND q.initial_quantity IS NOT NULL ORDER BY q.revision DESC LIMIT 1),l.initial_quantity)::text,'receipt',c.receipt)
        FROM versions v JOIN production_commands c ON c.id = v.command_id JOIN lots l ON l.id = v.lot_id
        WHERE c.sealed_at IS NOT NULL AND ({before}::bigint IS NULL OR v.revision < {before}) ORDER BY v.revision DESC LIMIT {take}")
        .select_as::<Value>().await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more
        .then(|| rows.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(json!({"data":rows,"next_before":next}))
}

pub async fn snapshot(lot: i64, revision: i32) -> laravel::Result<Value> {
    let data = history(lot, Some(i64::from(revision) + 1), 1).await?;
    let row = data["data"].as_array().and_then(|rows| rows.first()).or_abort(404)?;
    if row["revision"].as_i64() != Some(i64::from(revision)) {
        return Err(laravel::abort(404));
    }
    Ok(row.clone())
}

#[derive(db::FromRow)]
struct ManualAnchor {
    plan_version_id: i64,
    step_id: i64,
}
