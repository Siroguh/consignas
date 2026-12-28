use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, chamber_plans, production_commands as commands, setpoint_replay};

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
pub struct Withdrawal {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_on: Option<Date>,
    pub command_id: Uuid,
    pub expected_revision: i64,
    pub manual_id: i64,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Apply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_on: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_on: Option<Date>,
    pub command_id: Uuid,
    pub expected_revision: i64,
    pub reason: String,
    pub limits: Limits,
}

pub async fn apply(chamber: i64, actor: i64, input: &Apply) -> laravel::Result<Value> {
    let payload = json!({"chamber_id":chamber,"operation":"manual","input":input});
    validate(&input.limits)?;
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        control::lock_adjustable(chamber).await?;
        let today = commands::today()?;
        let on = input.starts_on.unwrap_or(today);
        if on.year() < 1 || on > today {
            invalid!(starts_on => "El inicio no puede ser futuro.");
        }
        if input.ends_on.is_some_and(|end| end <= on || end > today) {
            invalid!(ends_on => "La retirada debe ser posterior al inicio y no puede ser futura.");
        }
        let automatic = control::sync(chamber, today, actor, "synchronized", None).await?;
        let mut state = control::load(chamber).await?;
        if state.revision != input.expected_revision {
            return Err(laravel::abort(409));
        }
        let at = chamber_plans::instant(on)?;
        let past = if on < today {
            Some(setpoint_replay::start(chamber, at, None).await?)
        } else {
            None
        };
        let at = past.as_ref().map_or(at, |p| p.at);
        let snapshot = past.as_ref().map_or(&automatic["state"], |p| &p.state);
        let reference = snapshot["reference_lot_id"].as_i64().or_abort(409)?;
        let version = snapshot["plan_version_id"].as_i64().or_abort(409)?;
        let revision = snapshot["plan_revision_id"].as_i64().or_abort(409)?;
        let step = snapshot["step_id"].as_i64().or_abort(409)?;
        let next: Option<Date> = serde_json::from_value(snapshot["next_stage_on"].clone())?;
        let nominal = &snapshot["nominal"];
        let limits = serde_json::to_value(&input.limits)?;
        let reason = &input.reason;
        let command = commands::begin(input.command_id, actor, "manual", on, reason, &payload).await?;
        let manual = db::query!("INSERT INTO manual_setpoints(chamber_id, reference_lot_id, plan_revision_id, plan_version_id,
            step_id, starts_on, starts_at, next_stage_on, nominal, limits, command_id)
            VALUES ({chamber}, {reference}, {revision}, {version}, {step}, {on}, {at}, {next}, {nominal}, {limits}, {command}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        if let Some(start) = past {
            // A chamber traversed only in a historical registration has no live control snapshot yet.
            state.snapshot = Some(automatic["state"].clone());
            let change = control::Change { chamber, actor, command: Some(command) };
            let end = input.ends_on.map(chamber_plans::instant).transpose()?;
            let operation = setpoint_replay::Operation::Apply { manual, limits, end };
            let receipt = setpoint_replay::record(change, state, start, operation).await?;
            return commands::seal(command, receipt).await;
        }
        if let Some(previous) = state.active_manual_id {
            control::record_ending(previous, at, actor, "replaced", Some(command)).await?;
        }
        db::query!("UPDATE chamber_controls SET active_manual_id = {manual}, last_operation_on = {on} WHERE chamber_id = {chamber}").update().await?;
        let mut receipt = control::synchronize(chamber, on, actor, "manual_applied", Some(command), at).await?;
        receipt["manual_id"] = json!(manual);
        receipt["effective_at"] = json!(at);
        receipt["ended_at"] = Value::Null;
        commands::seal(command, receipt).await
    }).await
}

pub async fn withdraw(chamber: i64, actor: i64, input: &Withdrawal) -> laravel::Result<Value> {
    let payload = json!({"chamber_id": chamber, "operation": "withdraw", "input": input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        control::lock_adjustable(chamber).await?;
        let today = commands::today()?;
        let on = input.ends_on.unwrap_or(today);
        if on.year() < 1 || on > today {
            invalid!(ends_on => "La retirada no puede ser futura.");
        }
        control::sync(chamber, today, actor, "synchronized", None).await?;
        let state = control::load(chamber).await?;
        if state.revision != input.expected_revision || (on == today && state.active_manual_id != Some(input.manual_id))
        {
            return Err(laravel::abort(409));
        }
        let command = commands::begin(input.command_id, actor, "withdraw", on, &input.reason, &payload).await?;
        let at = chamber_plans::instant(on)?;
        if on < today {
            let change = control::Change {
                chamber,
                actor,
                command: Some(command),
            };
            let start = setpoint_replay::context(chamber, at, None).await?;
            let receipt = setpoint_replay::record(
                change,
                state,
                start,
                setpoint_replay::Operation::Withdraw(input.manual_id),
            )
            .await?;
            return commands::seal(command, receipt).await;
        }
        control::end_at(chamber, input.manual_id, at, actor, "withdrawn", Some(command)).await?;
        db::query!("UPDATE chamber_controls SET last_operation_on = {on} WHERE chamber_id = {chamber}")
            .update()
            .await?;
        let mut receipt = control::synchronize(chamber, on, actor, "manual_withdrawn", Some(command), at).await?;
        receipt["manual_id"] = json!(input.manual_id);
        receipt["effective_at"] = json!(at);
        receipt["ended_at"] = json!(at);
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
