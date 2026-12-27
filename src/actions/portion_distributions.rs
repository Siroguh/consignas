use std::collections::BTreeSet;

use laravel::{
    db,
    numeric::Decimal,
    prelude::*,
    str::{self, Uuid},
    time::civil::Date,
    validation::invalid,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, lot_intakes, movement_replay, production, production_commands as commands};
use crate::models::ProductionPolicy;

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct Allocation {
    #[validate(min_value(1))]
    destination_id: i64,
    quantity: String,
}

#[laravel::input]
#[derive(Serialize)]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Distribution {
    command_id: Uuid,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    occurred_on: Date,
    #[validate(min_items(1), max_items(1000))]
    allocations: Vec<Allocation>,
    #[validate(min_value(1))]
    next_reference_lot_id: Option<i64>,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn distribute(portion: i64, actor: i64, input: Distribution) -> laravel::Result<Value> {
    let payload = json!({"operation":"distribute","portion_id":portion,"input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let lot = db::query!(
            "SELECT id FROM lots WHERE id=(SELECT lot_id FROM lot_portions WHERE id={portion}) FOR NO KEY UPDATE"
        )
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
        if movement_replay::route_revision(lot).await? != input.expected_route_revision {
            return Err(laravel::abort(409));
        }
        let mut source = db::query!(
            "SELECT lot_id,chamber_id,quantity,starts_on AS occurred_on FROM effective_portion_stays
            WHERE id={portion} AND ends_on IS NULL"
        )
        .select_one_as::<production::Portion>()
        .await?
        .or_abort(409)?;
        let today = commands::today()?;
        if input.occurred_on < source.occurred_on || input.occurred_on > today {
            invalid!(occurred_on => "Comprueba la fecha de entrada y la fecha del reparto.");
        }
        let count = db::query!("SELECT count(*) FROM effective_movements WHERE lot_id={lot}")
            .scalar::<i64>()
            .await?
            .or_abort(500)?;
        if count as usize + input.allocations.len() > 1000 {
            invalid!(allocations => "El recorrido admite hasta 1000 movimientos.");
        }
        let mut chambers = BTreeSet::from([source.chamber_id]);
        let mut total = Decimal::from(0);
        let mut quantities = Vec::new();
        for item in &input.allocations {
            if !chambers.insert(item.destination_id) {
                invalid!(allocations => "Elige cámaras distintas entre sí y diferentes del origen.");
            }
            let quantity = production::quantity(&item.quantity)?;
            total += &quantity;
            quantities.push(quantity);
        }
        if total > source.quantity {
            invalid!(allocations => "El reparto supera las piezas disponibles.");
        }
        production::initial_departure(lot, portion, input.occurred_on).await?;
        for &id in &chambers {
            control::lock(id).await?;
        }
        production::destination(source.chamber_id, false).await?;
        for item in &input.allocations {
            lot_intakes::validate_destination(item.destination_id, false).await?;
        }
        for &id in &chambers {
            control::sync(id, today, actor, "synchronized", None).await?;
        }
        let root = commands::begin(
            input.command_id,
            actor,
            "distribute",
            input.occurred_on,
            &input.reason,
            &payload,
        )
        .await?;
        let mut remainder = Some(portion);
        let mut movements = Vec::new();
        for (item, quantity) in input.allocations.iter().zip(quantities) {
            let from = remainder.or_abort(409)?;
            let movement = commands::begin(
                str::uuid(),
                actor,
                "move",
                input.occurred_on,
                &input.reason,
                &json!({"operation":"distribution_move","distribution_id":root,"portion_id":from,"input":item}),
            )
            .await?;
            let (moved, rest) = production::split(from, &source, item.destination_id, &quantity, movement).await?;
            source.quantity -= quantity;
            remainder = rest;
            movements.push(
                commands::seal(
                    movement,
                    json!({"operation_id":movement,"lot_id":lot,"distribution_id":root,
                "consumed_portion_id":from,"moved_portion_id":moved,"remainder_portion_id":rest,
                "destination_id":item.destination_id,"quantity":item.quantity}),
                )
                .await?,
            );
        }
        let mut setpoints = Vec::new();
        for id in chambers {
            if id == source.chamber_id {
                production::reselect(
                    id,
                    today,
                    actor,
                    root,
                    input.next_reference_lot_id,
                    "reference_departed",
                )
                .await?;
            } else {
                production::reselect(id, today, actor, root, None, "reference_replaced").await?;
            }
            production::touch(id, input.occurred_on).await?;
            setpoints.push(control::sync(id, today, actor, "portion_distributed", Some(root)).await?);
        }
        commands::seal(
            root,
            json!({"operation_id":root,"lot_id":lot,"movements":movements,"setpoints":setpoints,
            "remainder_portion_id":remainder,"remaining_quantity":source.quantity.to_string(),
            "intake":lot_intakes::snapshot(lot).await?,"route_revision":movement_replay::route_revision(lot).await?}),
        )
        .await
    })
    .await
}
