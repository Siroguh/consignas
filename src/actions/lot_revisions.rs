use std::collections::BTreeMap;

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::{Sometimes, invalid};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    chamber_control as control, movement_replay, movement_revisions::ReferenceChoice, plan_stages, production,
    production_commands as commands,
};
use crate::models::Lot;

#[derive(Serialize)]
pub struct Correction {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub code: String,
    pub created_on: Date,
    pub reason: String,
    pub reference_choices: Vec<ReferenceChoice>,
}

pub struct Patch {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub code: Sometimes<String>,
    pub created_on: Sometimes<Date>,
    pub reason: String,
    pub reference_choices: Vec<ReferenceChoice>,
}

pub async fn patch(lot: i64, actor: i64, input: Patch) -> laravel::Result<Value> {
    let mut fields = json!({"command_id":input.command_id,"expected_revision":input.expected_revision,
        "expected_route_revision":input.expected_route_revision,"reason":input.reason,"reference_choices":input.reference_choices});
    if let Some(code) = input.code.present() {
        fields["code"] = json!(code);
    }
    if let Some(created_on) = input.created_on.present() {
        fields["created_on"] = json!(created_on);
    }
    let payload = json!({"actor_id":actor,"operation":"patch_lot","lot_id":lot,"input":fields});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        if input.code.is_missing() && input.created_on.is_missing() {
            invalid!(code => "Supply a code or origin date to correct.");
        }
        let before = lock(lot).await?;
        let correction = Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            code: input.code.present().cloned().unwrap_or_else(|| before.code.clone()),
            created_on: input.created_on.present().copied().unwrap_or(before.created_on),
            reason: input.reason,
            reference_choices: input.reference_choices,
        };
        apply(lot, actor, &correction, &payload, before).await
    })
    .await
}

pub async fn publish(lot: i64, actor: i64, input: &Correction) -> laravel::Result<Value> {
    let payload = json!({"actor_id":actor,"operation":"correct_lot","lot_id":lot,"input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let before = lock(lot).await?;
        apply(lot, actor, input, &payload, before).await
    })
    .await
}

async fn lock(lot: i64) -> laravel::Result<Lot> {
    db::query!("SELECT id FROM lots WHERE id = {lot} FOR NO KEY UPDATE")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    Lot::find_or_fail(lot).await
}

async fn apply(lot: i64, actor: i64, input: &Correction, payload: &Value, before: Lot) -> laravel::Result<Value> {
    if input.code.trim().is_empty()
        || input.code.len() > 255
        || !(0..i32::MAX).contains(&input.expected_revision)
        || input.created_on.year() < 1
        || input.created_on > commands::today()?
        || input.reference_choices.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    if before.revision != input.expected_revision
        || movement_replay::route_revision(lot).await? != input.expected_route_revision
    {
        return Err(laravel::abort(409));
    }
    let intake = db::query!("SELECT received_on FROM effective_lot_intakes WHERE lot_id = {lot}")
        .scalar::<Date>()
        .await?;
    if intake.is_some_and(|received| input.created_on != received) {
        invalid!(created_on => "Correct the lot intake to change its initial date and derived transition together.");
    }
    let received = match intake {
        Some(received) => received,
        None => db::query!(
            "SELECT c.occurred_on FROM lots l JOIN production_commands c ON c.id = l.command_id WHERE l.id = {lot}"
        )
        .scalar::<Date>()
        .await?
        .or_abort(404)?,
    };
    if input.created_on > received {
        invalid!(created_on => "The origin date cannot be later than the recorded reception.");
    }
    let chambers = db::query!("SELECT DISTINCT chamber_id FROM lot_portions WHERE lot_id = {lot} ORDER BY chamber_id")
        .select_as::<i64>()
        .await?;
    let mut choices = BTreeMap::new();
    for choice in &input.reference_choices {
        if !chambers.contains(&choice.chamber_id) || choices.insert(choice.chamber_id, choice.lot_id).is_some() {
            invalid!(reference_choices => "Choose at most one reference for each affected chamber.");
        }
    }
    let today = commands::today()?;
    for chamber in &chambers {
        control::lock(*chamber).await?;
    }
    for chamber in &chambers {
        control::sync(*chamber, today, actor, "synchronized", None).await?;
    }
    let staged = stage(actor, input, payload, before).await?;
    complete(actor, input, staged, &chambers, intake.is_some()).await
}

pub(crate) struct Staged {
    command: i64,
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
        "INSERT INTO lot_revisions(lot_id,revision,previous_id,command_id,code,created_on)
            VALUES ({lot},{revision},{before.revision_id},{command},{input.code},{input.created_on}) RETURNING id"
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
    automatic: bool,
) -> laravel::Result<Value> {
    let Staged { command, id, before } = staged;
    let lot = before.id;
    let revision = before.revision + 1;
    let today = commands::today()?;
    let choices: BTreeMap<_, _> = input
        .reference_choices
        .iter()
        .map(|choice| (choice.chamber_id, choice.lot_id))
        .collect();
    let mut setpoints = Vec::new();
    for chamber in chambers {
        if automatic {
            production::reselect_automatic(*chamber, today, actor, command, "reference_replaced").await?;
        } else {
            production::reselect(
                *chamber,
                today,
                actor,
                command,
                choices.get(chamber).copied(),
                "reference_replaced",
            )
            .await?;
        }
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
    ) SELECT to_jsonb(v) || jsonb_build_object('actor_id',c.actor_id,'recorded_at',c.recorded_at,'reason',c.reason,
        'unit',l.unit,'initial_quantity',l.initial_quantity::text,'receipt',c.receipt)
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
