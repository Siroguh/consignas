use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, production_commands as commands};

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub temperature_min: String,
    pub temperature_max: String,
    pub humidity_min: String,
    pub humidity_max: String,
}

#[derive(Serialize)]
pub struct Apply {
    pub command_id: Uuid,
    pub expected_revision: i64,
    pub reason: String,
    pub limits: Limits,
}

#[derive(Serialize)]
pub struct Withdrawal {
    pub command_id: Uuid,
    pub expected_revision: i64,
    pub manual_id: i64,
    pub reason: String,
}

#[derive(Serialize)]
pub struct SimpleApply {
    pub command_id: Uuid,
    pub expected_revision: Option<i64>,
    pub reason: Option<String>,
    pub limits: Limits,
}

pub async fn apply(chamber: i64, actor: i64, input: &Apply) -> laravel::Result<Value> {
    let payload = json!({"actor_id": actor, "chamber_id": chamber, "operation": "manual", "input": input});
    apply_with_payload(
        chamber,
        actor,
        &SimpleApply {
            command_id: input.command_id,
            expected_revision: Some(input.expected_revision),
            reason: Some(input.reason.clone()),
            limits: input.limits.clone(),
        },
        payload,
    )
    .await
}

pub async fn apply_simple(chamber: i64, actor: i64, input: &SimpleApply) -> laravel::Result<Value> {
    if let (Some(expected_revision), Some(reason)) = (input.expected_revision, input.reason.as_ref()) {
        return apply(
            chamber,
            actor,
            &Apply {
                command_id: input.command_id,
                expected_revision,
                reason: reason.clone(),
                limits: input.limits.clone(),
            },
        )
        .await;
    }
    let payload = json!({"actor_id":actor,"chamber_id":chamber,"operation":"manual_simple","input":input});
    apply_with_payload(chamber, actor, input, payload).await
}

async fn apply_with_payload(chamber: i64, actor: i64, input: &SimpleApply, payload: Value) -> laravel::Result<Value> {
    validate(&input.limits)?;
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? { return Ok(receipt); }
        control::lock(chamber).await?;
        let on = commands::today()?;
        let automatic = control::sync(chamber, on, actor, "synchronized", None).await?;
        let state = control::load(chamber).await?;
        if input.expected_revision.is_some_and(|expected| state.revision != expected) { return Err(laravel::abort(409)); }
        let reference = state.reference_lot_id.or_abort(409)?;
        let snapshot = &automatic["state"];
        let version = snapshot["plan_version_id"].as_i64().or_abort(409)?;
        let revision = snapshot["plan_revision_id"].as_i64().or_abort(409)?;
        let step = snapshot["step_id"].as_i64().or_abort(409)?;
        let next: Option<laravel::time::civil::Date> = serde_json::from_value(snapshot["next_stage_on"].clone())?;
        let nominal = &snapshot["nominal"];
        let limits = serde_json::to_value(&input.limits)?;
        let reason = input.reason.as_deref().unwrap_or("Cambio manual de consigna");
        let command = commands::begin(input.command_id, actor, "manual", on, reason, &payload).await?;
        if let Some(manual) = state.active_manual_id {
            control::end_manual(chamber, manual, on, actor, "replaced", Some(command)).await?;
        }
        let manual = db::query!("INSERT INTO manual_setpoints(chamber_id, reference_lot_id, plan_revision_id, plan_version_id,
            step_id, starts_on, next_stage_on, nominal, limits, command_id)
            VALUES ({chamber}, {reference}, {revision}, {version}, {step}, {on}, {next}, {nominal}, {limits}, {command}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        db::query!("UPDATE chamber_controls SET active_manual_id = {manual}, last_operation_on = {on} WHERE chamber_id = {chamber}").update().await?;
        let receipt = control::sync(chamber, on, actor, "manual_applied", Some(command)).await?;
        commands::seal(command, receipt).await
    }).await
}

pub async fn withdraw(chamber: i64, actor: i64, input: &Withdrawal) -> laravel::Result<Value> {
    let payload = json!({"actor_id": actor, "chamber_id": chamber, "operation": "withdraw", "input": input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        control::lock(chamber).await?;
        let on = commands::today()?;
        control::sync(chamber, on, actor, "synchronized", None).await?;
        let state = control::load(chamber).await?;
        if state.revision != input.expected_revision || state.active_manual_id != Some(input.manual_id) {
            return Err(laravel::abort(409));
        }
        let command = commands::begin(input.command_id, actor, "withdraw", on, &input.reason, &payload).await?;
        control::end_manual(chamber, input.manual_id, on, actor, "withdrawn", Some(command)).await?;
        db::query!("UPDATE chamber_controls SET last_operation_on = {on} WHERE chamber_id = {chamber}")
            .update()
            .await?;
        let receipt = control::sync(chamber, on, actor, "manual_withdrawn", Some(command)).await?;
        commands::seal(command, receipt).await
    })
    .await
}

fn validate(limits: &Limits) -> laravel::Result<()> {
    let tmin = commands::decimal(&limits.temperature_min, "limits.temperature_min")?;
    let tmax = commands::decimal(&limits.temperature_max, "limits.temperature_max")?;
    let hmin = commands::decimal(&limits.humidity_min, "limits.humidity_min")?;
    let hmax = commands::decimal(&limits.humidity_max, "limits.humidity_max")?;
    if tmin > tmax {
        invalid!("limits.temperature_max" => "Maximum must be at least minimum.");
    }
    if hmin < Decimal::from(0) || hmin > Decimal::from(100) {
        invalid!("limits.humidity_min" => "Humidity must be between 0 and 100.");
    }
    if hmax < hmin || hmax > Decimal::from(100) {
        invalid!("limits.humidity_max" => "Maximum must be at least minimum and at most 100.");
    }
    Ok(())
}
