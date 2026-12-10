use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, production_commands as commands};

#[derive(Serialize)]
pub struct Reception {
    pub command_id: Uuid,
    pub code: String,
    pub created_on: Date,
    pub unit: String,
    pub quantity: String,
    pub chamber_id: i64,
    pub occurred_on: Date,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Movement {
    pub command_id: Uuid,
    pub quantity: String,
    pub destination_id: i64,
    pub occurred_on: Date,
    pub next_reference_lot_id: Option<i64>,
    pub reason: String,
}

pub async fn receive(actor: i64, input: &Reception) -> laravel::Result<Value> {
    let quantity = quantity(&input.quantity)?;
    if input.code.trim().is_empty()
        || input.code.len() > 255
        || input.unit != "pieces"
        || input.created_on.year() < 1
        || input.occurred_on < input.created_on
        || input.occurred_on > commands::today()?
    {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id": actor, "operation": "receive", "input": input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? { return Ok(receipt); }
        control::lock(input.chamber_id).await?;
        destination(input.chamber_id, false).await?;
        chronology(input.chamber_id, input.occurred_on).await?;
        control::sync(input.chamber_id, input.occurred_on, actor, "synchronized", None).await?;
        let command = commands::begin(input.command_id, actor, "receive", input.occurred_on, &input.reason, &payload).await?;
        let lot = db::query!("INSERT INTO lots(code, created_on, unit, initial_quantity, command_id)
            VALUES ({input.code}, {input.created_on}, {input.unit}, {quantity}, {command}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        let portion = output(lot, input.chamber_id, &quantity, None, command).await?;
        reselect(input.chamber_id, input.occurred_on, actor, command, None, "reference_replaced").await?;
        touch(input.chamber_id, input.occurred_on).await?;
        let state = control::sync(input.chamber_id, input.occurred_on, actor, "lot_received", Some(command)).await?;
        commands::seal(command, json!({"operation_id": command, "lot_id": lot, "portion_id": portion, "quantity": input.quantity, "unit": input.unit, "setpoint": state})).await
    }).await
}

pub async fn move_portion(portion: i64, actor: i64, input: &Movement) -> laravel::Result<Value> {
    move_declared(portion, actor, input, false).await
}

pub(crate) async fn move_declared(
    portion: i64,
    actor: i64,
    input: &Movement,
    position_confirmation: bool,
) -> laravel::Result<Value> {
    let quantity = quantity(&input.quantity)?;
    if input.occurred_on.year() < 1 || input.occurred_on > commands::today()? {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id": actor, "operation": if position_confirmation {"position_confirmation"}else{"move"}, "portion_id": portion, "input": input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let original = db::query!(
            "SELECT p.lot_id, p.chamber_id, p.quantity, p.starts_on AS occurred_on FROM effective_portions p
            WHERE p.id = {portion}"
        )
        .select_one_as::<Portion>()
        .await?
        .or_abort(404)?;
        // Serialize route edits without blocking foreign-key evidence for other chamber occupants...
        db::query!("SELECT id FROM lots WHERE id = {original.lot_id} FOR NO KEY UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        let count = db::query!("SELECT count(*) FROM effective_movements WHERE lot_id={original.lot_id}")
            .scalar::<i64>().await?.unwrap_or(0);
        if count >= 1000 {
            invalid!(portion => "A lot supports at most 1000 movements; this operation would exceed the editable route limit.");
        }
        if db::query!("SELECT EXISTS(SELECT 1 FROM lot_intakes i LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
            LEFT JOIN effective_movements m ON m.movement_id=t.command_id
            WHERE i.lot_id={original.lot_id} AND (t.lot_id IS NULL OR m.status='cancelled'))")
            .scalar::<bool>().await?.unwrap_or(true)
        {
            invalid!(portion => "The initial stay in chamber 102 ends automatically after 15 calendar days.");
        }
        if db::query!("SELECT EXISTS(SELECT 1 FROM portion_consumptions WHERE portion_id = {portion})")
            .scalar::<bool>()
            .await?
            .unwrap_or(true)
        {
            return Err(laravel::abort(409));
        }
        if quantity > original.quantity
            || input.occurred_on < original.occurred_on
            || original.chamber_id == input.destination_id
        {
            return Err(laravel::abort(422));
        }
        let mut chambers = [original.chamber_id, input.destination_id];
        chambers.sort();
        for chamber in chambers {
            control::lock(chamber).await?;
        }
        let today = commands::today()?;
        let terminal = destination(input.destination_id, true).await?;
        let source_kind = db::query!("SELECT kind FROM chambers WHERE id = {original.chamber_id}")
            .scalar::<String>()
            .await?
            .or_abort(404)?;
        if source_kind == "terminal" {
            return Err(laravel::abort(409));
        }
        // Expire scheduled overrides before processing the movement's reference change.
        control::sync(original.chamber_id, today, actor, "synchronized", None).await?;
        control::sync(input.destination_id, today, actor, "synchronized", None).await?;
        let command = commands::begin(
            input.command_id,
            actor,
            "move",
            input.occurred_on,
            &input.reason,
            &payload,
        )
        .await?;
        db::query!("INSERT INTO portion_consumptions(portion_id, command_id) VALUES ({portion}, {command})")
            .insert()
            .await?;
        let moved = output(original.lot_id, input.destination_id, &quantity, Some(portion), command).await?;
        let remaining = &original.quantity - &quantity;
        let remainder = if remaining > Decimal::from(0) {
            Some(output(original.lot_id, original.chamber_id, &remaining, Some(portion), command).await?)
        } else {
            None
        };
        reselect(
            original.chamber_id,
            today,
            actor,
            command,
            input.next_reference_lot_id,
            "reference_departed",
        )
        .await?;
        if !terminal {
            reselect(input.destination_id, today, actor, command, None, "reference_replaced").await?;
        }
        for chamber in chambers {
            touch(chamber, input.occurred_on).await?;
        }
        let source_state = control::sync(
            original.chamber_id,
            today,
            actor,
            "portion_departed",
            Some(command),
        )
        .await?;
        let destination_state = control::sync(
            input.destination_id,
            today,
            actor,
            "portion_arrived",
            Some(command),
        )
        .await?;
        commands::seal(
            command,
            json!({"operation_id": command, "lot_id": original.lot_id, "consumed_portion_id": portion, "moved_portion_id": moved,
            "remainder_portion_id": remainder, "source": source_state, "destination": destination_state,
            "fact_basis":if position_confirmation {"position_confirmation"}else{"declared_movement"}}),
        )
        .await
    })
    .await
}

pub(super) async fn output(
    lot: i64,
    chamber: i64,
    quantity: &Decimal,
    parent: Option<i64>,
    command: i64,
) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO lot_portions(lot_id, chamber_id, quantity, parent_id, command_id)
        VALUES ({lot}, {chamber}, {quantity}, {parent}, {command}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .or_abort(500)
}

pub(super) async fn reselect(
    chamber: i64,
    on: Date,
    actor: i64,
    command: i64,
    chosen: Option<i64>,
    cause: &str,
) -> laravel::Result<()> {
    reselect_with_policy(chamber, on, actor, command, ReferenceSelection::Manual(chosen), cause).await
}

pub(super) async fn reselect_automatic(
    chamber: i64,
    on: Date,
    actor: i64,
    command: i64,
    cause: &str,
) -> laravel::Result<()> {
    reselect_with_policy(chamber, on, actor, command, ReferenceSelection::Automatic, cause).await
}

enum ReferenceSelection {
    Manual(Option<i64>),
    Automatic,
}

async fn reselect_with_policy(
    chamber: i64,
    on: Date,
    actor: i64,
    command: i64,
    selection: ReferenceSelection,
    cause: &str,
) -> laravel::Result<()> {
    if control::deferred().await? {
        return Ok(());
    }
    let state = control::load(chamber).await?;
    let candidates = db::query!(
        "WITH occupants AS (SELECT DISTINCT l.id, l.created_on FROM effective_lots l JOIN lot_portions p ON p.lot_id = l.id
         WHERE p.chamber_id = {chamber} AND EXISTS(SELECT 1 FROM chambers WHERE id = p.chamber_id AND kind <> 'terminal')
            AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id))
        SELECT id FROM occupants WHERE created_on = (SELECT min(created_on) FROM occupants) ORDER BY id"
    )
    .select_as::<i64>()
    .await?;
    if state.reference_lot_id.is_some_and(|id| candidates.contains(&id)) {
        return Ok(());
    }
    let chosen = match selection {
        ReferenceSelection::Manual(chosen) => chosen,
        ReferenceSelection::Automatic => candidates.first().copied(),
    };
    let next = match (candidates.as_slice(), chosen) {
        ([], None) => None,
        ([only], None) => Some(*only),
        (_, Some(id)) if candidates.contains(&id) => Some(id),
        _ => invalid!(next_reference_lot_id => "Choose one of the oldest remaining lots when their origin dates tie."),
    };
    if let Some(manual) = state.active_manual_id {
        control::end_manual(
            chamber,
            manual,
            on,
            actor,
            if next.is_some() { cause } else { "empty" },
            Some(command),
        )
        .await?;
    }
    db::query!("UPDATE chamber_controls SET reference_lot_id = {next} WHERE chamber_id = {chamber}")
        .update()
        .await?;
    Ok(())
}

pub(super) async fn destination(chamber: i64, allow_terminal: bool) -> laravel::Result<bool> {
    let value = db::query!("SELECT kind, archived_at IS NOT NULL AS archived FROM chambers WHERE id = {chamber}")
        .select_one_as::<Destination>()
        .await?
        .or_abort(404)?;
    if value.archived || (value.kind == "terminal" && !allow_terminal) {
        return Err(laravel::abort(422));
    }
    Ok(value.kind == "terminal")
}

async fn chronology(chamber: i64, on: Date) -> laravel::Result<()> {
    if control::load(chamber)
        .await?
        .last_operation_on
        .is_some_and(|last| on < last)
    {
        return Err(laravel::abort(409));
    }
    let later = db::query!(
        "SELECT EXISTS(SELECT 1 FROM chamber_setpoint_history WHERE chamber_id = {chamber} AND effective_on > {on})"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(true);
    if later {
        return Err(laravel::abort(409));
    }
    Ok(())
}

pub(super) async fn touch(chamber: i64, on: Date) -> laravel::Result<()> {
    db::query!(
        "UPDATE chamber_controls SET last_operation_on = GREATEST(last_operation_on, {on}) WHERE chamber_id = {chamber}"
    )
    .update()
    .await?;
    Ok(())
}

pub(super) fn quantity(value: &str) -> laravel::Result<Decimal> {
    let quantity = commands::decimal(value, "quantity")?;
    if quantity <= Decimal::from(0) || !quantity.is_integer() {
        invalid!(quantity => "Use a positive whole number of pieces.");
    }
    Ok(quantity)
}

#[derive(db::FromRow)]
struct Portion {
    lot_id: i64,
    chamber_id: i64,
    quantity: Decimal,
    occurred_on: Date,
}
#[derive(db::FromRow)]
struct Destination {
    kind: String,
    archived: bool,
}
