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
pub struct Movement {
    pub command_id: Uuid,
    pub quantity: String,
    pub destination_id: i64,
    pub occurred_on: Date,
    pub next_reference_lot_id: Option<i64>,
    pub reason: String,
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
    let payload = json!({"operation": if position_confirmation {"position_confirmation"}else{"move"}, "portion_id": portion, "input": input});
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
        let initial = initial_departure(original.lot_id, portion, input.occurred_on).await?;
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
        if initial {
            super::lot_intakes::validate_destination(input.destination_id, false).await?;
        }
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
        let (moved, remainder) = split(portion, &original, input.destination_id, &quantity, command).await?;
        reselect(
            original.chamber_id,
            today,
            actor,
            command,
            input.next_reference_lot_id,
        )
        .await?;
        if !terminal {
            reselect(input.destination_id, today, actor, command, None).await?;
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

pub(super) async fn initial_departure(lot: i64, portion: i64, on: Date) -> laravel::Result<bool> {
    let Some((scheduled, due)) = db::query!("SELECT i.destination_id IS NOT NULL,i.due_on
        FROM effective_lot_intakes i LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
        LEFT JOIN effective_movements m ON m.movement_id=t.command_id
        WHERE i.lot_id={lot} AND (t.lot_id IS NULL OR m.status='cancelled')
        AND (i.destination_id IS NOT NULL OR EXISTS(SELECT 1 FROM initial_stay(i.lot_id) s WHERE s.portion_id={portion}))")
        .select_one_as::<(bool,Date)>().await? else { return Ok(false); };
    if scheduled {
        invalid!(portion => "Esta recepción ya tiene un traslado automático programado.");
    }
    if on < due {
        invalid!(occurred_on => "La salida de 102 requiere 15 días naturales desde la recepción.");
    }
    Ok(true)
}

pub(super) async fn split(
    portion: i64,
    original: &Portion,
    destination: i64,
    quantity: &Decimal,
    command: i64,
) -> laravel::Result<(i64, Option<i64>)> {
    db::query!("INSERT INTO portion_consumptions(portion_id, command_id) VALUES ({portion}, {command})")
        .insert()
        .await?;
    let moved = output(original.lot_id, destination, quantity, Some(portion), command).await?;
    let remaining = &original.quantity - quantity;
    let remainder = if remaining > Decimal::from(0) {
        Some(output(original.lot_id, original.chamber_id, &remaining, Some(portion), command).await?)
    } else {
        None
    };
    Ok((moved, remainder))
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
) -> laravel::Result<()> {
    reselect_with_policy(chamber, on, actor, command, ReferenceSelection::Manual(chosen)).await
}

pub async fn reselect_automatic(chamber: i64, on: Date, actor: i64, command: i64) -> laravel::Result<()> {
    reselect_with_policy(chamber, on, actor, command, ReferenceSelection::Automatic).await
}

enum ReferenceSelection {
    Manual(Option<i64>),
    Automatic,
}

async fn reference_candidates(chamber: i64, departing: Option<i64>) -> laravel::Result<Vec<i64>> {
    db::query!(
        "WITH occupants AS (SELECT DISTINCT l.id, l.created_on FROM effective_lots l JOIN lot_portions p ON p.lot_id = l.id
         WHERE p.chamber_id = {chamber} AND p.id IS DISTINCT FROM {departing}::bigint
            AND EXISTS(SELECT 1 FROM chambers WHERE id = p.chamber_id AND kind <> 'terminal')
            AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id))
        SELECT id FROM occupants WHERE created_on = (SELECT min(created_on) FROM occupants) ORDER BY id"
    )
    .select_as::<i64>()
    .await
}

pub async fn departure_choices(portion: i64) -> laravel::Result<Vec<i64>> {
    let chamber = db::query!(
        "SELECT chamber_id FROM lot_portions WHERE id={portion}
        AND NOT EXISTS(SELECT 1 FROM portion_consumptions WHERE portion_id={portion})"
    )
    .scalar::<i64>()
    .await?
    .or_abort(409)?;
    let candidates = reference_candidates(chamber, Some(portion)).await?;
    if candidates.len() < 2
        || chamber == super::lot_intakes::initial_chamber().await?
        || control::load(chamber)
            .await?
            .reference_lot_id
            .is_some_and(|id| candidates.contains(&id))
    {
        return Ok(Vec::new());
    }
    Ok(candidates)
}

async fn reselect_with_policy(
    chamber: i64,
    on: Date,
    actor: i64,
    command: i64,
    selection: ReferenceSelection,
) -> laravel::Result<()> {
    if control::deferred().await? {
        return Ok(());
    }
    let state = control::load(chamber).await?;
    let candidates = reference_candidates(chamber, None).await?;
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
        ([first, ..], choice) if chamber == super::lot_intakes::initial_chamber().await? => {
            if choice.is_some_and(|id| id != *first) {
                invalid!(next_reference_lot_id => "La referencia de salado se selecciona automáticamente.");
            }
            Some(*first)
        }
        (_, Some(id)) if candidates.contains(&id) => Some(id),
        _ => invalid!(next_reference_lot_id => "Choose one of the oldest remaining lots when their origin dates tie."),
    };
    if next.is_none()
        && let Some(manual) = state.active_manual_id
    {
        control::end_manual(chamber, manual, on, actor, "empty", Some(command)).await?;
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
pub(super) struct Portion {
    pub lot_id: i64,
    pub chamber_id: i64,
    pub quantity: Decimal,
    pub occurred_on: Date,
}
#[derive(db::FromRow)]
struct Destination {
    kind: String,
    archived: bool,
}
