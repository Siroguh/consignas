use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::{self, Uuid};
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, production, production_commands as commands};

pub const INITIAL_CHAMBER_CODE: &str = "villarroya-01-01-102";

#[derive(Serialize)]
pub struct Reception {
    pub command_id: Uuid,
    pub code: String,
    pub quantity: String,
    pub occurred_on: Date,
    pub destination_id: Option<i64>,
    pub reason: String,
}

pub fn due_on(received_on: Date) -> laravel::Result<Date> {
    received_on.checked_add(15.days()).map_err(|_| laravel::abort(422))
}

pub async fn initial_chamber() -> laravel::Result<i64> {
    db::query!("SELECT id FROM chambers WHERE code = {INITIAL_CHAMBER_CODE}")
        .scalar::<i64>()
        .await?
        .or_abort(422)
}

pub(crate) async fn validate_destination(chamber: i64, allow_archived: bool) -> laravel::Result<()> {
    let valid = db::query!(
        "SELECT kind='chamber' AND ({allow_archived} OR archived_at IS NULL) FROM chambers WHERE id={chamber}"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if !valid {
        invalid!(destination_id => "Choose an active processing chamber.");
    }
    Ok(())
}

pub async fn receive(actor: i64, input: &Reception) -> laravel::Result<Value> {
    let quantity = production::quantity(&input.quantity)?;
    let today = commands::today()?;
    if input.code.trim().is_empty()
        || input.code.len() > 255
        || input.occurred_on.year() < 1
        || input.occurred_on > today
    {
        return Err(laravel::abort(422));
    }
    due_on(input.occurred_on)?;
    let payload = json!({"operation":"receive_intake","input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let chamber = initial_chamber().await?;
        if input.destination_id == Some(chamber) {
            invalid!(destination_id => "Receive in chamber 102 and choose a different next chamber.");
        }
        let mut chambers = vec![chamber];
        chambers.extend(input.destination_id);
        chambers.sort();
        for &id in &chambers {
            control::lock(id).await?;
            validate_destination(id, false).await?;
        }
        let today = commands::today()?;
        for id in chambers {
            control::sync(id, today, actor, "synchronized", None).await?;
        }
        let command = commands::begin(
            input.command_id,
            actor,
            "receive",
            input.occurred_on,
            &input.reason,
            &payload,
        )
        .await?;
        let lot = db::query!(
            "INSERT INTO lots(code,created_on,unit,initial_quantity,command_id)
            VALUES({input.code},{input.occurred_on},'pieces',{quantity},{command}) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .or_abort(500)?;
        let portion = production::output(lot, chamber, &quantity, None, command).await?;
        db::query!(
            "INSERT INTO lot_intakes(lot_id,chamber_id,received_on,destination_id,command_id)
            VALUES({lot},{chamber},{input.occurred_on},{input.destination_id},{command})"
        )
        .insert()
        .await?;
        let (current_chamber, current_portion) = if let Some(destination) = input.destination_id
            && due_on(input.occurred_on)? <= today
        {
            transfer_due_without_initial_sync(lot).await?;
            let current = db::query!(
                "SELECT p.id FROM lot_portions p WHERE p.lot_id={lot}
                AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)"
            )
            .scalar::<i64>()
            .await?
            .or_abort(500)?;
            (destination, current)
        } else {
            production::reselect_automatic(chamber, today, actor, command, "reference_replaced").await?;
            production::touch(chamber, input.occurred_on).await?;
            (chamber, portion)
        };
        let state = control::sync(current_chamber, today, actor, "lot_received", Some(command)).await?;
        commands::seal(
            command,
            json!({"operation_id":command,"lot_id":lot,"portion_id":current_portion,"initial_portion_id":portion,
            "quantity":input.quantity,"unit":"pieces","setpoint":state,"intake":snapshot(lot).await?}),
        )
        .await
    })
    .await
}

pub async fn snapshot(lot: i64) -> laravel::Result<Option<Value>> {
    db::query!(
        "SELECT to_jsonb(i) || jsonb_build_object(
        'timezone','Europe/Madrid','duration_days',15,
        'exit_on',CASE WHEN i.destination_id IS NOT NULL THEN i.due_on WHEN s.remaining IS NULL THEN s.last_exit END,
        'destination_entered_on',CASE WHEN i.destination_id IS NOT NULL THEN i.due_on END,
        'pending_portion_id',s.remaining,
        'status',CASE WHEN i.destination_id IS NULL THEN CASE WHEN s.remaining IS NULL THEN 'transferred'
            WHEN s.last_exit IS NULL THEN 'pending' ELSE 'partial' END
            WHEN t.lot_id IS NULL OR m.status='cancelled' THEN 'pending' ELSE 'transferred' END,
        'movement_id',t.command_id,'recorded_at',c.recorded_at,'reason',c.reason)
        FROM effective_lot_intakes i JOIN production_commands c ON c.id=i.latest_command_id
        LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
        LEFT JOIN effective_movements m ON m.movement_id=t.command_id
        LEFT JOIN LATERAL (SELECT max(portion_id) FILTER (WHERE movement_id IS NULL) AS remaining,
            max(occurred_on) FILTER (WHERE destination_id IS NOT NULL) AS last_exit FROM initial_stay(i.lot_id)
            WHERE i.destination_id IS NULL) s ON true WHERE i.lot_id={lot}"
    )
    .scalar::<Value>()
    .await
}

pub async fn blocks_archive(chamber: i64) -> laravel::Result<bool> {
    db::query!(
        "SELECT EXISTS(SELECT 1 FROM chambers WHERE id={chamber} AND code={INITIAL_CHAMBER_CODE})
        OR EXISTS(SELECT 1 FROM effective_lot_intakes i LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
            LEFT JOIN effective_movements m ON m.movement_id=t.command_id
            WHERE i.destination_id={chamber} AND (t.lot_id IS NULL OR m.status='cancelled'))"
    )
    .scalar::<bool>()
    .await?
    .or_abort(500)
}

pub async fn sync_due() -> laravel::Result<usize> {
    let today = commands::today()?;
    let lots = db::query!(
        "SELECT i.lot_id FROM effective_lot_intakes i
        LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
        LEFT JOIN effective_movements m ON m.movement_id=t.command_id
        WHERE i.destination_id IS NOT NULL AND i.due_on <= {today} AND (t.lot_id IS NULL OR m.status='cancelled')
        ORDER BY i.due_on,i.lot_id"
    )
    .select_as::<i64>()
    .await?;
    let mut transferred = 0;
    for lot in lots {
        transferred += usize::from(transfer_due(lot).await?);
    }
    Ok(transferred)
}

pub async fn transfer_due(lot: i64) -> laravel::Result<bool> {
    Box::pin(transfer(lot, true)).await
}

pub(crate) async fn transfer_due_without_initial_sync(lot: i64) -> laravel::Result<bool> {
    Box::pin(transfer(lot, false)).await
}

async fn transfer(lot: i64, sync_before: bool) -> laravel::Result<bool> {
    db::transaction(async |_| {
        db::query!("SELECT id FROM lots WHERE id={lot} FOR NO KEY UPDATE")
            .scalar::<i64>().await?.or_abort(404)?;
        let today = commands::today()?;
        let Some(intake) = db::query!("SELECT i.chamber_id,i.destination_id,i.due_on,t.command_id AS movement_id,
            m.revision AS movement_revision FROM effective_lot_intakes i
            LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
            LEFT JOIN effective_movements m ON m.movement_id=t.command_id
            WHERE i.lot_id={lot} AND i.destination_id IS NOT NULL AND i.due_on <= {today} AND (t.lot_id IS NULL OR m.status='cancelled')")
            .select_one_as::<DueIntake>().await? else { return Ok(false); };
        let actor = control::system_actor().await?;
        if let Some(movement) = intake.movement_id {
            if sync_before {
                let chambers=db::query!("SELECT chamber_id FROM lot_portions WHERE lot_id={lot}
                    UNION SELECT {intake.destination_id}::bigint ORDER BY chamber_id").select_as::<i64>().await?;
                for chamber in &chambers {control::lock(*chamber).await?;}
                for chamber in &chambers {control::sync(*chamber,commands::today()?,actor,"synchronized",None).await?;}
            }
            validate_destination(intake.destination_id, false).await?;
            let quantity = db::query!("SELECT initial_quantity::text FROM effective_lots WHERE id={lot}")
                .scalar::<String>().await?.or_abort(404)?;
            super::movement_revisions::replay_managed(movement, actor, &super::movement_revisions::Correction {
                command_id: str::uuid(),
                expected_revision: intake.movement_revision.or_abort(409)?,
                expected_route_revision: super::movement_replay::route_revision(lot).await?,
                status: "corrected".into(),
                destination_id: Some(intake.destination_id),
                quantity: Some(quantity),
                occurred_on: intake.due_on,
                reason: "Automatic transfer after 15 calendar days in chamber 102".into(),
                reference_choices: vec![],
                descendants: vec![],
                reviewed_changes:None,
            }).await?;
            return Ok(true);
        }
        let mut chambers = [intake.chamber_id, intake.destination_id];
        chambers.sort();
        for chamber in chambers {
            control::lock(chamber).await?;
            validate_destination(chamber, false).await?;
        }
        let portions = db::query!("SELECT p.id,p.quantity FROM lot_portions p WHERE p.lot_id={lot}
            AND p.chamber_id={intake.chamber_id}
            AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id=p.id)")
            .select_as::<Portion>().await?;
        let [portion] = portions.as_slice() else { return Err(laravel::abort(409)); };
        if sync_before {
            for chamber in chambers {
                control::sync(chamber, today, actor, "synchronized", None).await?;
            }
        }
        let key = str::uuid();
        let payload = json!({"operation":"automatic_intake_transfer","lot_id":lot,
            "received_in":INITIAL_CHAMBER_CODE,"duration_days":15,"timezone":"Europe/Madrid",
            "due_on":intake.due_on,"destination_id":intake.destination_id,
            "input":{"quantity":portion.quantity.to_string(),"destination_id":intake.destination_id,"occurred_on":intake.due_on},
            "reference_policy":"retain-oldest-otherwise-lowest-lot-id"});
        let command = commands::begin(key, actor, "move", intake.due_on,
            "Automatic transfer after 15 calendar days in chamber 102", &payload).await?;
        db::query!("INSERT INTO portion_consumptions(portion_id,command_id) VALUES({portion.id},{command})").insert().await?;
        let moved = production::output(lot, intake.destination_id, &portion.quantity, Some(portion.id), command).await?;
        db::query!("INSERT INTO lot_intake_transfers(lot_id,command_id) VALUES({lot},{command})").insert().await?;
        let mut setpoints = Vec::new();
        for chamber in chambers {
            production::reselect_automatic(chamber, today, actor, command, "reference_departed").await?;
            production::touch(chamber, intake.due_on).await?;
            setpoints.push(control::sync(chamber, today, actor, "automatic_intake_transfer", Some(command)).await?);
        }
        commands::seal(command, json!({"operation_id":command,"lot_id":lot,"consumed_portion_id":portion.id,
            "moved_portion_id":moved,"remainder_portion_id":null,"occurred_on":intake.due_on,
            "quantity":portion.quantity.to_string(),"setpoints":setpoints,"intake":snapshot(lot).await?,
            "reference_policy":"retain-oldest-otherwise-lowest-lot-id"})).await?;
        Ok(true)
    }).await
}

#[derive(db::FromRow)]
struct DueIntake {
    chamber_id: i64,
    destination_id: i64,
    due_on: Date,
    movement_id: Option<i64>,
    movement_revision: Option<i32>,
}

#[derive(db::FromRow)]
struct Portion {
    id: i64,
    quantity: Decimal,
}
