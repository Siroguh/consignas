use laravel::{db, str::Uuid, time::civil::Date, validation::invalid};
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, chamber_plans, production_commands as commands, setpoint_replay as replay};

#[derive(Serialize)]
pub struct Confirmation {
    pub command_id: Uuid,
    pub expected_revision: i64,
    pub step_id: i64,
    pub applied_on: Date,
}

async fn target(chamber: i64, on: Date) -> laravel::Result<(control::Control, replay::Context)> {
    control::lock_adjustable(chamber).await?;
    let today = commands::today()?;
    if on.year() < 1 || on > today {
        invalid!(applied_on => "La fecha de ajuste no puede ser futura.");
    }
    let live = control::sync(chamber, today, control::system_actor().await?, "synchronized", None).await?;
    let mut current = control::load(chamber).await?;
    current.snapshot = Some(live["state"].clone());
    let at = chamber_plans::instant(on)?;
    let start = replay::start(chamber, at, current.reference_lot_id.filter(|_| on == today)).await?;
    if start.state["nominal"].is_null() {
        invalid!(applied_on => "No hay lote con plan conocido en esa fecha.");
    }
    if on == today && start.state["step_id"] != live["state"]["step_id"] {
        return Err(laravel::abort(409));
    }
    Ok((current, start))
}

pub async fn preview(chamber: i64, on: Date) -> laravel::Result<Value> {
    db::transaction(async |_| {
        let (current,start)=target(chamber,on).await?;
        Ok(json!({"revision":current.revision,"step_id":start.state["step_id"],"nominal":start.state["nominal"],"applied_on":on}))
    }).await
}

pub async fn confirm(chamber: i64, actor: i64, input: Confirmation) -> laravel::Result<Value> {
    let payload = json!({"chamber_id":chamber,"operation":"confirm_setpoint","input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let on = input.applied_on;
        let (state, start) = target(chamber, on).await?;
        if state.revision != input.expected_revision || start.state["step_id"] != input.step_id {
            return Err(laravel::abort(409));
        }
        let command = commands::begin(
            input.command_id,
            actor,
            "confirm_setpoint",
            on,
            "Consigna del plan aplicada en la cámara",
            &payload,
        )
        .await?;
        let receipt = if on < commands::today()? {
            let change = control::Change {
                chamber,
                actor,
                command: Some(command),
            };
            replay::record(change, state, start, replay::Operation::Confirm).await?
        } else {
            let at = chamber_plans::instant(on)?;
            if let Some(manual) = state.active_manual_id {
                control::end_at(chamber, manual, at, actor, "withdrawn", Some(command)).await?;
            }
            super::production::touch(chamber, on).await?;
            let mut receipt = control::synchronize(chamber, on, actor, "setpoint_confirmed", Some(command), at).await?;
            receipt["effective_at"] = json!(at);
            receipt
        };
        commands::seal(command, receipt).await
    })
    .await
}
