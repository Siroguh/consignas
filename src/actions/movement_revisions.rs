use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, production, production_commands as commands};

#[derive(Serialize)]
pub struct Correction {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub status: String,
    pub destination_id: Option<i64>,
    pub quantity: Option<String>,
    pub occurred_on: Date,
    pub reason: String,
    pub reference_choices: Vec<ReferenceChoice>,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceChoice {
    #[validate(min_value(1))]
    pub chamber_id: i64,
    #[validate(min_value(1))]
    pub lot_id: i64,
}

pub async fn publish(movement: i64, actor: i64, input: &Correction) -> laravel::Result<Value> {
    let quantity = validate(input)?;
    let payload = json!({"actor_id":actor,"operation":"correct_movement","movement_id":movement,"input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? { return Ok(receipt); }
        let original = db::query!("SELECT p.id, p.lot_id, p.chamber_id, p.quantity, created.occurred_on
            FROM production_commands m JOIN portion_consumptions c ON c.command_id = m.id
            JOIN lot_portions p ON p.id = c.portion_id JOIN production_commands created ON created.id = p.command_id
            WHERE m.id = {movement} AND m.kind = 'move' AND m.sealed_at IS NOT NULL")
            .select_one_as::<Original>().await?.or_abort(404)?;
        db::query!("SELECT id FROM lots WHERE id = {original.lot_id} FOR UPDATE").scalar::<i64>().await?.or_abort(404)?;
        let previous = db::query!("SELECT id, revision, command_id FROM movement_revisions WHERE movement_id = {movement} ORDER BY revision DESC LIMIT 1")
            .select_one_as::<Previous>().await?;
        if previous.as_ref().map_or(0, |row| row.revision) != input.expected_revision { return Err(laravel::abort(409)); }
        if input.occurred_on < original.occurred_on || quantity.as_ref().is_some_and(|q| *q > original.quantity)
            || input.destination_id == Some(original.chamber_id) { return Err(laravel::abort(422)); }
        let replaced = previous.as_ref().map_or(movement, |row| row.command_id);
        let consumed = db::query!("SELECT EXISTS(SELECT 1 FROM lot_portions p JOIN portion_consumptions c ON c.portion_id = p.id WHERE p.command_id = {replaced})")
            .scalar::<bool>().await?.unwrap_or(true);
        if consumed { return Err(laravel::abort(409)); }
        let mut chambers = db::query!("SELECT DISTINCT chamber_id FROM lot_portions WHERE command_id = {replaced}").select_as::<i64>().await?;
        chambers.push(original.chamber_id);
        if let Some(destination) = input.destination_id { chambers.push(destination); }
        chambers.sort(); chambers.dedup();
        if input.reference_choices.iter().any(|choice| !chambers.contains(&choice.chamber_id)) {
            invalid!(reference_choices => "Only chambers affected by the correction may have a reference choice.");
        }
        let today = commands::today()?;
        for chamber in &chambers {
            control::lock(*chamber).await?;
            control::sync(*chamber, today, actor, "synchronized", None).await?;
        }
        if let Some(destination) = input.destination_id {
            production::destination(destination, true).await?;
        }
        let command = commands::begin(input.command_id, actor, "correct_movement", input.occurred_on, &input.reason, &payload).await?;
        let previous_id = previous.map(|row| row.id);
        let revision = input.expected_revision + 1;
        let id = db::query!("INSERT INTO movement_revisions(movement_id, revision, previous_id, command_id, status, destination_id, quantity, occurred_on)
            VALUES ({movement}, {revision}, {previous_id}, {command}, {input.status}, {input.destination_id}, {quantity}, {input.occurred_on}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        db::query!("INSERT INTO portion_consumptions(portion_id, command_id) SELECT id, {command} FROM lot_portions WHERE command_id = {replaced}").insert().await?;
        let mut outputs = Vec::new();
        if let (Some(destination), Some(quantity)) = (input.destination_id, quantity.as_ref()) {
            outputs.push(production::output(original.lot_id, destination, quantity, Some(original.id), command).await?);
            let remainder = &original.quantity - quantity;
            if remainder > Decimal::from(0) {
                outputs.push(production::output(original.lot_id, original.chamber_id, &remainder, Some(original.id), command).await?);
            }
        } else {
            outputs.push(production::output(original.lot_id, original.chamber_id, &original.quantity, Some(original.id), command).await?);
        }
        let mut setpoints = Vec::new();
        for chamber in &chambers {
            let choice = input.reference_choices.iter().find(|choice| choice.chamber_id == *chamber).map(|choice| choice.lot_id);
            production::reselect(*chamber, today, actor, command, choice, "reference_replaced").await?;
            setpoints.push(control::sync(*chamber, today, actor, "movement_corrected", Some(command)).await?);
            db::query!("UPDATE chamber_controls SET last_operation_on = GREATEST(last_operation_on, {today}) WHERE chamber_id = {chamber}").update().await?;
        }
        commands::seal(command, json!({"operation_id":command,"movement_id":movement,"revision_id":id,"revision":revision,
            "previous_id":previous_id,"status":input.status,"lot_id":original.lot_id,"portion_ids":outputs,"setpoints":setpoints})).await
    }).await
}

fn validate(input: &Correction) -> laravel::Result<Option<Decimal>> {
    if !(0..i32::MAX).contains(&input.expected_revision)
        || input.occurred_on.year() < 1
        || input.occurred_on > commands::today()?
        || input.reference_choices.len() > 3
    {
        return Err(laravel::abort(422));
    }
    let mut ids: Vec<_> = input.reference_choices.iter().map(|choice| choice.chamber_id).collect();
    ids.sort();
    ids.dedup();
    if ids.len() != input.reference_choices.len() {
        invalid!(reference_choices => "Choose at most one reference per chamber.");
    }
    match (input.status.as_str(), input.destination_id, &input.quantity) {
        ("cancelled", None, None) => Ok(None),
        ("corrected", Some(destination), Some(value)) if destination > 0 => {
            let quantity = commands::decimal(value, "quantity")?;
            if quantity <= Decimal::from(0) {
                invalid!(quantity => "Quantity must be positive.");
            }
            Ok(Some(quantity))
        }
        _ => invalid!(status => "Corrections require destination and quantity; cancellation requires both to be null."),
    }
}

#[derive(db::FromRow)]
struct Original {
    id: i64,
    lot_id: i64,
    chamber_id: i64,
    quantity: Decimal,
    occurred_on: Date,
}
#[derive(db::FromRow)]
struct Previous {
    id: i64,
    revision: i32,
    command_id: i64,
}
