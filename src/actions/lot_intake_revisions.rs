use laravel::db;
use laravel::prelude::*;
use laravel::str::{self, Uuid};
use laravel::time::civil::Date;
use laravel::validation::{Sometimes, invalid};
use serde_json::{Value, json};

use super::{
    chamber_control, lot_intakes, lot_revisions, movement_replay, movement_revisions, production_commands as commands,
};
use crate::models::Lot;

pub struct Patch {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub received_on: Sometimes<Date>,
    pub destination_id: Sometimes<i64>,
    pub reason: String,
    pub descendants: Vec<movement_revisions::Descendant>,
    pub reviewed_changes: Option<Value>,
}

pub async fn patch(lot: i64, actor: i64, input: Patch) -> laravel::Result<Value> {
    let mut fields = json!({"command_id":input.command_id,"expected_revision":input.expected_revision,
        "expected_route_revision":input.expected_route_revision,"reason":input.reason});
    if !input.descendants.is_empty() {
        fields["descendants"] = json!(input.descendants);
    }
    if let Some(reviewed) = &input.reviewed_changes {
        fields["reviewed_changes"] = reviewed.clone();
    }
    if let Some(on) = input.received_on.present() {
        fields["received_on"] = json!(on);
    }
    if let Some(destination) = input.destination_id.present() {
        fields["destination_id"] = json!(destination);
    }
    let payload = json!({"operation":"correct_intake","lot_id":lot,"input":fields});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        if input.received_on.is_missing() && input.destination_id.is_missing() {
            invalid!(received_on => "Supply an initial date or destination to correct.");
        }
        db::query!("SELECT id FROM lots WHERE id = {lot} FOR NO KEY UPDATE")
            .scalar::<i64>().await?.or_abort(404)?;
        let current = Lot::find_or_fail(lot).await?;
        let intake = db::query!("SELECT chamber_id,received_on,destination_id,revision_id,revision
            FROM effective_lot_intakes WHERE lot_id = {lot}").select_one_as::<Intake>().await?.or_abort(404)?;
        if !(0..i32::MAX).contains(&input.expected_revision) {
            return Err(laravel::abort(422));
        }
        if intake.revision != input.expected_revision || movement_replay::route_revision(lot).await? != input.expected_route_revision {
            return Err(laravel::abort(409));
        }
        let today = commands::today()?;
        let received_on = input.received_on.present().copied().unwrap_or(intake.received_on);
        if intake.destination_id.is_none() && (!input.destination_id.is_missing() || !input.descendants.is_empty()) {
            invalid!(destination_id => "El reparto se registra desde las porciones del lote.");
        }
        let destination = input.destination_id.present().copied().or(intake.destination_id);
        if received_on.year() < 1 || received_on > today {
            invalid!(received_on => "Use a non-future initial date.");
        }
        if destination.is_some_and(|id| id == intake.chamber_id || id <= 0) {
            invalid!(destination_id => "Choose a processing chamber other than chamber 102.");
        }
        let due_on = lot_intakes::due_on(received_on)?;
        if destination.is_none() && db::query!("SELECT EXISTS(SELECT 1 FROM initial_stay({lot})
            WHERE occurred_on < {received_on} OR (destination_id IS NOT NULL AND occurred_on < {due_on}))")
            .scalar::<bool>().await?.unwrap_or(true) {
            invalid!(received_on => "La nueva fecha no respeta los 15 días previos al reparto registrado.");
        }
        let knowledge=super::lot_history::show(lot).await?;
        if knowledge["gaps"].as_array().is_some_and(|gaps|gaps.iter().any(|gap|gap["from"].as_str().is_some_and(|from|from<due_on.to_string().as_str()))) {
            invalid!(received_on => "Resolve history gaps overlapping the corrected mandatory stay before changing the intake date.");
        }
        let mut chambers = db::query!("SELECT DISTINCT chamber_id FROM lot_portions WHERE lot_id = {lot}").select_as::<i64>().await?;
        chambers.extend(destination);
        chambers.extend(input.descendants.iter().filter_map(|descendant|descendant.definition.destination_id));
        chambers.sort_unstable();
        chambers.dedup();
        for chamber in &chambers {
            chamber_control::lock(*chamber).await?;
        }
        let movement = db::query!("SELECT m.movement_id,m.input_portion_id,m.command_id,m.revision_id,m.revision,m.status,
            m.destination_id,m.quantity::text AS quantity,m.occurred_on FROM lot_intake_transfers t
            JOIN effective_movements m ON m.movement_id = t.command_id WHERE t.lot_id = {lot}")
            .select_one_as::<movement_replay::Movement>().await?;
        let historical_destination = destination == intake.destination_id && due_on <= today
            && movement.as_ref().is_some_and(|movement| movement.status == "corrected");
        if let Some(id) = destination {
            lot_intakes::validate_destination(id, historical_destination).await?;
        }
        let movement_correction = movement.as_ref().map(|movement| {
            let (status, target, quantity, occurred_on) = if due_on <= today {
                ("corrected", destination, Some(current.initial_quantity.to_string()), due_on)
            } else {
                ("cancelled", None, None, received_on)
            };
            movement_revisions::Correction {
                command_id:str::uuid(),expected_revision:movement.revision,expected_route_revision:input.expected_route_revision,
                status:status.into(),destination_id:target,quantity,occurred_on,reason:input.reason.clone(),
                reference_choices:vec![],descendants:input.descendants,reviewed_changes:None,
            }
        });
        if let (Some(movement),Some(correction)) = (&movement,&movement_correction) {
            let plan = movement_replay::prepare_intake(lot,movement.movement_id,correction,received_on).await?;
            if plan.steps.len()>1 {
                let changes = json!({"received_on":received_on,"destination_id":destination,"movements":movement_replay::changes(&plan)});
                match &input.reviewed_changes {
                    None=>return Ok(json!({"review_required":true,"changes":changes,"input":payload["input"],"route_revision":input.expected_route_revision})),
                    Some(reviewed) if reviewed==&changes=>{},
                    _=>return Err(laravel::abort(409)),
                }
            }
        }
        for chamber in &chambers {
            chamber_control::sync(*chamber, today, actor, "synchronized", None).await?;
        }
        let before = lot_intakes::snapshot(lot).await?.or_abort(404)?;
        let command = commands::begin(input.command_id, actor, "correct_intake", today, &input.reason, &payload).await?;
        let revision = intake.revision + 1;
        let revision_id = db::query!("INSERT INTO lot_intake_revisions(lot_id,revision,previous_id,received_on,destination_id,command_id)
            VALUES({lot},{revision},{intake.revision_id},{received_on},{destination},{command}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        let lot_correction = lot_revisions::Correction {
            command_id: str::uuid(), expected_revision: current.revision,
            expected_route_revision: movement_replay::route_revision(lot).await?,
            code: current.code.clone(), created_on: received_on, initial_quantity:None, reason: input.reason.clone(),
        };
        let lot_payload = json!({"operation":"correct_lot","lot_id":lot,"intake_command_id":command,"input":lot_correction});
        // Make reference selection observe the final origin before any route replay changes occupancy...
        let staged_lot = lot_revisions::stage(actor, &lot_correction, &lot_payload, current).await?;
        let movement_receipt = if let (Some(movement),Some(mut correction)) = (movement,movement_correction) {
            correction.expected_route_revision=movement_replay::route_revision(lot).await?;
            Some(movement_revisions::replay_managed(movement.movement_id, actor, &correction).await?)
        } else {
            lot_intakes::transfer_due_without_initial_sync(lot).await?;
            None
        };
        let lot_receipt = lot_revisions::complete(actor, &lot_correction, staged_lot, &chambers).await?;
        commands::seal(command, json!({"operation_id":command,"lot_id":lot,"revision_id":revision_id,
            "revision":revision,"previous_id":intake.revision_id,"before":before,
            "data":lot_intakes::snapshot(lot).await?,"lot_revision":lot_receipt,"movement_revision":movement_receipt,
            "route_revision":movement_replay::route_revision(lot).await?})).await
    }).await
}

pub async fn history(lot: i64, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    db::query!("SELECT lot_id FROM lot_intakes WHERE lot_id = {lot}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let take = i64::from(limit) + 1;
    let mut rows = db::query!("WITH versions AS (
        SELECT NULL::bigint AS id,lot_id,0 AS revision,NULL::bigint AS previous_id,received_on,destination_id,due_on,command_id
            FROM lot_intakes WHERE lot_id = {lot}
        UNION ALL SELECT id,lot_id,revision,previous_id,received_on,destination_id,due_on,command_id
            FROM lot_intake_revisions WHERE lot_id = {lot}
    ) SELECT to_jsonb(v) || jsonb_build_object('recorded_at',c.recorded_at,'reason',c.reason,
        'receipt',c.receipt,'timezone','Europe/Madrid','duration_days',15,
        'exit_on',CASE WHEN v.destination_id IS NOT NULL THEN v.due_on END,
        'destination_entered_on',CASE WHEN v.destination_id IS NOT NULL THEN v.due_on END)
        FROM versions v JOIN production_commands c ON c.id = v.command_id
        WHERE c.sealed_at IS NOT NULL AND ({before}::bigint IS NULL OR v.revision < {before})
        ORDER BY v.revision DESC LIMIT {take}").select_as::<Value>().await?;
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
struct Intake {
    chamber_id: i64,
    received_on: Date,
    destination_id: Option<i64>,
    revision_id: Option<i64>,
    revision: i32,
}
