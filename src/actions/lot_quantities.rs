use laravel::{
    db,
    prelude::*,
    str::{self, Uuid},
    validation::invalid,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    chamber_control as control, lot_revisions, movement_replay as replay, movement_revisions as movements, production,
    production_commands as commands,
};
use crate::models::{Lot, ProductionPolicy};

#[laravel::input]
#[derive(Serialize)]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Correction {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(min_value(1))]
    expected_route_revision: i64,
    initial_quantity: String,
    #[validate(required, max_length(4096))]
    reason: String,
    #[serde(default)]
    #[validate(max_items(999))]
    descendants: Vec<movements::Descendant>,
    reviewed_changes: Option<Value>,
}

pub async fn correct(lot: i64, actor: i64, input: Correction) -> laravel::Result<Value> {
    let quantity = production::quantity(&input.initial_quantity)?;
    let payload = json!({"operation":"correct_initial_quantity","lot_id":lot,"input":input});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        db::query!("SELECT id FROM lots WHERE id={lot} FOR NO KEY UPDATE")
            .scalar::<i64>().await?.or_abort(404)?;
        let before = Lot::find_or_fail(lot).await?;
        if before.revision != input.expected_revision || replay::route_revision(lot).await? != input.expected_route_revision {
            return Err(laravel::abort(409));
        }
        if quantity == before.initial_quantity {
            invalid!(initial_quantity => "La cantidad inicial no ha cambiado.");
        }
        let (old,room) = db::query!("SELECT p.id,p.chamber_id FROM effective_portions p JOIN lot_intakes i ON i.lot_id=p.lot_id
            WHERE p.lot_id={lot} AND p.parent_id IS NULL").select_one_as::<(i64,i64)>().await?.or_abort(409)?;
        let correction = lot_revisions::Correction {
            command_id: input.command_id, expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision, code: before.code.clone(),
            created_on: before.created_on, initial_quantity: Some(quantity.clone()), reason: input.reason,
        };
        let plan = prepare(lot, room, &correction, input.descendants).await?;
        let changes = json!({"before_quantity":before.initial_quantity.to_string(),"initial_quantity":quantity.to_string(),
            "chamber_id":room,"movements":replay::changes(&plan)});
        match input.reviewed_changes {
            None => return Ok(json!({"review_required":true,"changes":changes,"route_revision":input.expected_route_revision})),
            Some(reviewed) if reviewed == changes => {},
            _ => return Err(laravel::abort(409)),
        }
        let today = commands::today()?;
        let chambers: Vec<_> = plan.chambers.iter().copied().collect();
        for &id in &chambers { control::lock(id).await?; }
        for &id in &chambers { control::sync(id,today,actor,"synchronized",None).await?; }
        let archived = movements::archived_stock(lot).await?;
        let staged = lot_revisions::stage(actor,&correction,&payload,before).await?;
        let command = staged.command;
        db::query!("INSERT INTO portion_consumptions(portion_id,command_id) SELECT {old},{command}
            WHERE NOT EXISTS(SELECT 1 FROM portion_consumptions WHERE portion_id={old})").insert().await?;
        let new = production::output(lot,room,&quantity,None,command).await?;
        replay_transfer(lot,actor,command,new,&correction.reason,plan).await?;
        movements::check_stock(lot,&archived).await?;
        lot_revisions::complete(actor,&correction,staged,&chambers).await
    }).await
}

async fn prepare(
    lot: i64,
    room: i64,
    input: &lot_revisions::Correction,
    descendants: Vec<movements::Descendant>,
) -> laravel::Result<replay::Replay> {
    let managed = db::query!(
        "SELECT m.movement_id,m.input_portion_id,m.command_id,m.revision_id,m.revision,m.status,
        m.destination_id,m.quantity::text AS quantity,m.occurred_on FROM lot_intake_transfers t
        JOIN effective_movements m ON m.movement_id=t.command_id WHERE t.lot_id={lot}"
    )
    .select_one_as::<replay::Movement>()
    .await?;
    let Some(m) = managed else {
        if !descendants.is_empty() {
            invalid!(descendants => "No hay movimientos posteriores a la recepción.");
        }
        return Ok(replay::Replay {
            steps: vec![],
            chambers: [room].into(),
        });
    };
    let quantity = input.initial_quantity.as_ref().or_abort(500)?;
    let correction = movements::Correction {
        command_id: input.command_id,
        expected_revision: m.revision,
        expected_route_revision: input.expected_route_revision,
        status: m.status,
        destination_id: m.destination_id,
        quantity: m.quantity.map(|_| quantity.to_string()),
        occurred_on: m.occurred_on,
        reason: input.reason.clone(),
        reference_choices: vec![],
        descendants,
        reviewed_changes: None,
    };
    replay::prepare_quantity(lot, m.movement_id, &correction, quantity).await
}

async fn replay_transfer(
    lot: i64,
    actor: i64,
    command: i64,
    portion: i64,
    reason: &str,
    mut plan: replay::Replay,
) -> laravel::Result<()> {
    let Some(first) = plan.steps.first_mut() else {
        return Ok(());
    };
    let replay::Input::Existing(source) = &mut first.input else {
        return Err(laravel::abort(409));
    };
    source.id = portion;
    let root = commands::begin(str::uuid(),actor,"correct_movement",first.definition.occurred_on,reason,
        &json!({"operation":"resize_intake_transfer","lot_command_id":command,"movement_id":first.previous.movement_id,"definition":first.definition})).await?;
    let receipts = movements::write_steps(lot, actor, root, reason, &plan).await?;
    let mut receipt = receipts.first().cloned().or_abort(500)?;
    receipt["replayed_movements"] = json!(receipts);
    commands::seal(root, receipt).await?;
    Ok(())
}
