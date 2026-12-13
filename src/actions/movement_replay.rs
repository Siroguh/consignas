use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde_json::{Value, json};

use super::movement_revisions::{Correction, Definition, PortionReference};

#[derive(Clone, db::FromRow)]
pub struct Movement {
    pub movement_id: i64,
    pub input_portion_id: i64,
    pub command_id: i64,
    pub revision_id: Option<i64>,
    pub revision: i32,
    pub status: String,
    pub destination_id: Option<i64>,
    pub quantity: Option<String>,
    pub occurred_on: Date,
}

#[derive(Clone, db::FromRow)]
pub struct Portion {
    pub id: i64,
    pub command_id: i64,
    pub chamber_id: i64,
    pub quantity: Decimal,
    pub starts_on: Date,
}

#[derive(Clone)]
pub enum Input {
    Existing(Portion),
    Rebuilt(PortionReference),
}

pub struct Output {
    pub branch: &'static str,
    pub chamber_id: i64,
    pub quantity: Decimal,
    pub starts_on: Date,
}

pub struct Step {
    pub previous: Movement,
    pub definition: Definition,
    pub input: Input,
    pub outputs: Vec<Output>,
}

pub struct Replay {
    pub steps: Vec<Step>,
    pub chambers: BTreeSet<i64>,
}

pub async fn route_revision(lot: i64) -> laravel::Result<i64> {
    db::query!(
        "SELECT (SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id = {lot})
        + (SELECT count(*) FROM lot_revisions WHERE lot_id = {lot})"
    )
    .scalar::<i64>()
    .await?
    .or_abort(404)
}

pub async fn prepare(lot: i64, movement: i64, correction: &Correction) -> laravel::Result<Replay> {
    prepare_route(lot, movement, correction, false, None, None).await
}

pub(crate) async fn prepare_managed(lot: i64, movement: i64, correction: &Correction) -> laravel::Result<Replay> {
    prepare_route(lot, movement, correction, true, None, None).await
}

pub(crate) async fn prepare_intake(
    lot: i64,
    movement: i64,
    correction: &Correction,
    origin: Date,
) -> laravel::Result<Replay> {
    prepare_route(lot, movement, correction, true, Some(origin), None).await
}

pub(crate) async fn prepare_quantity(
    lot: i64,
    movement: i64,
    correction: &Correction,
    quantity: &Decimal,
) -> laravel::Result<Replay> {
    prepare_route(lot, movement, correction, true, None, Some(quantity)).await
}

pub fn changes(plan: &Replay) -> Value {
    json!(plan.steps.iter().map(|step| json!({
        "movement_id":step.previous.movement_id,"expected_revision":step.previous.revision,
        "before":{"status":step.previous.status,"destination_id":step.previous.destination_id,
            "quantity":step.previous.quantity,"occurred_on":step.previous.occurred_on,"input_portion_id":step.previous.input_portion_id},
        "after":step.definition,
        "input":match &step.input {Input::Existing(p)=>json!({"portion_id":p.id,"chamber_id":p.chamber_id,"starts_on":p.starts_on}),Input::Rebuilt(r)=>json!(r)},
        "outputs":step.outputs.iter().map(|p|json!({"branch":p.branch,"chamber_id":p.chamber_id,"quantity":p.quantity.to_string(),"starts_on":p.starts_on})).collect::<Vec<_>>()
    })).collect::<Vec<_>>())
}

async fn prepare_route(
    lot: i64,
    movement: i64,
    correction: &Correction,
    automatic: bool,
    origin: Option<Date>,
    resized: Option<&Decimal>,
) -> laravel::Result<Replay> {
    let route = db::query!("SELECT movement_id,input_portion_id,command_id,revision_id,revision,status,
        destination_id,quantity::text AS quantity,occurred_on FROM effective_movements WHERE lot_id = {lot} ORDER BY movement_id LIMIT 1001")
        .select_as::<Movement>().await?;
    if route.len() > 1000 {
        invalid!(descendants => "A correction supports routes with at most 1000 movements.");
    }
    let portions =
        db::query!("SELECT id,command_id,chamber_id,quantity,starts_on FROM effective_portions WHERE lot_id = {lot}")
            .select_as::<Portion>()
            .await?;
    let by_movement: BTreeMap<_, _> = route.iter().map(|m| (m.movement_id, m)).collect();
    let by_command: BTreeMap<_, _> = route.iter().map(|m| (m.command_id, m)).collect();
    let by_portion: BTreeMap<_, _> = portions.iter().map(|p| (p.id, p)).collect();
    let root = by_movement.get(&movement).or_abort(404)?;
    if root.revision != correction.expected_revision {
        return Err(laravel::abort(409));
    }
    let mut children: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for node in &route {
        let input = by_portion.get(&node.input_portion_id).or_abort(409)?;
        children.entry(input.command_id).or_default().push(node.movement_id);
    }
    let mut affected = BTreeSet::new();
    let mut queue = vec![movement];
    while let Some(id) = queue.pop() {
        if affected.insert(id) {
            let parent = by_movement.get(&id).or_abort(409)?;
            if let Some(descendants) = children.get(&parent.command_id) {
                queue.extend(descendants);
            }
        }
    }
    let current = route_revision(lot).await?;
    if correction.expected_route_revision != current {
        return Err(laravel::abort(409));
    }
    let mut overrides = BTreeMap::new();
    for entry in &correction.descendants {
        if entry.movement_id == movement
            || !affected.contains(&entry.movement_id)
            || overrides.insert(entry.movement_id, entry).is_some()
        {
            invalid!(descendants => "Specify each affected descendant at most once; unrelated movements are not allowed.");
        }
        let previous = by_movement.get(&entry.movement_id).or_abort(409)?;
        if previous.revision != entry.expected_revision {
            return Err(laravel::abort(409));
        }
    }
    let mut pending = Vec::new();
    let mut chambers = BTreeSet::new();
    for node in route.iter().filter(|m| affected.contains(&m.movement_id)) {
        let old_input = *by_portion.get(&node.input_portion_id).or_abort(409)?;
        chambers.insert(old_input.chamber_id);
        chambers.extend(
            portions
                .iter()
                .filter(|p| p.command_id == node.command_id)
                .map(|p| p.chamber_id),
        );
        let definition = if node.movement_id == movement {
            correction.definition()
        } else if let Some(entry) = overrides.get(&node.movement_id) {
            entry.definition.clone()
        } else {
            Definition {
                status: node.status.clone(),
                destination_id: node.destination_id,
                quantity: node.quantity.clone(),
                occurred_on: node.occurred_on,
            }
        };
        definition.validate()?;
        if node.revision == i32::MAX {
            return Err(laravel::abort(409));
        }
        if let Some(destination) = definition.destination_id
            && (node.movement_id == movement || overrides.contains_key(&node.movement_id))
            && !(automatic && node.status == "corrected" && node.destination_id == Some(destination))
        {
            super::production::destination(destination, true).await?;
        }
        let input = if node.movement_id == movement {
            let mut input = old_input.clone();
            if let Some(origin) = origin {
                input.starts_on = origin;
            }
            if let Some(quantity) = resized {
                input.quantity.clone_from(quantity);
            }
            Input::Existing(input)
        } else if let Some(reference) = overrides.get(&node.movement_id).and_then(|entry| entry.input.as_ref()) {
            if !affected.contains(&reference.movement_id) || reference.movement_id == node.movement_id {
                invalid!(descendants => "An input must name another movement in the affected route.");
            }
            Input::Rebuilt(reference.clone())
        } else {
            let parent = by_command.get(&old_input.command_id).or_abort(409)?;
            Input::Rebuilt(PortionReference {
                movement_id: parent.movement_id,
                branch: branch(parent, old_input).into(),
            })
        };
        pending.push(Step {
            previous: node.clone(),
            definition,
            input,
            outputs: vec![],
        });
    }
    let terminal = db::query!("SELECT id FROM chambers WHERE kind = 'terminal'")
        .select_as::<i64>()
        .await?;
    let mut steps: Vec<Step> = Vec::new();
    let mut completed: BTreeMap<i64, usize> = BTreeMap::new();
    let mut used = BTreeSet::new();
    while !pending.is_empty() {
        let Some(index) = pending.iter().position(|node| match &node.input {
            Input::Existing(_) => true,
            Input::Rebuilt(reference) => completed.contains_key(&reference.movement_id),
        }) else {
            invalid!(descendants => "The proposed provenance contains a cycle.");
        };
        let mut step = pending.remove(index);
        let (source, available, starts_on) = match &step.input {
            Input::Existing(portion) => (portion.chamber_id, portion.quantity.clone(), portion.starts_on),
            Input::Rebuilt(reference) => {
                if !used.insert((reference.movement_id, reference.branch.clone())) {
                    invalid!(descendants => "Two movements cannot consume the same rebuilt portion.");
                }
                let parent = &steps[*completed.get(&reference.movement_id).or_abort(500)?];
                let Some(output) = parent.outputs.iter().find(|p| p.branch == reference.branch) else {
                    invalid!(descendants => "A required branch disappeared; specify the descendant's input explicitly.");
                };
                (output.chamber_id, output.quantity.clone(), output.starts_on)
            }
        };
        if step.definition.occurred_on < starts_on || terminal.contains(&source) {
            invalid!(descendants => "A movement cannot precede its input or consume a finalized portion.");
        }
        let on = step.definition.occurred_on;
        // Full transfers follow their input; a partial transfer keeps its declared count unless explicitly edited.
        if resized.is_some()
            && !overrides.contains_key(&step.previous.movement_id)
            && let Some(value) = &step.previous.quantity
            && super::production_commands::decimal(value, "quantity")?
                == by_portion[&step.previous.input_portion_id].quantity
        {
            step.definition.quantity = Some(available.to_string());
        }
        if let (Some(destination), Some(value)) = (step.definition.destination_id, &step.definition.quantity) {
            let quantity = super::production_commands::decimal(value, "quantity")?;
            if destination == source || quantity > available {
                invalid!(descendants => "The corrected route has an invalid destination or insufficient quantity.");
            }
            let remaining = &available - &quantity;
            step.outputs.push(Output {
                branch: "moved",
                chamber_id: destination,
                quantity,
                starts_on: on,
            });
            if remaining > Decimal::from(0) {
                step.outputs.push(Output {
                    branch: "remainder",
                    chamber_id: source,
                    quantity: remaining,
                    starts_on: on,
                });
            }
        } else {
            step.outputs.push(Output {
                branch: "restored",
                chamber_id: source,
                quantity: available,
                starts_on: on,
            });
        }
        chambers.insert(source);
        chambers.extend(step.outputs.iter().map(|p| p.chamber_id));
        completed.insert(step.previous.movement_id, steps.len());
        steps.push(step);
    }
    Ok(Replay { steps, chambers })
}

fn branch(movement: &Movement, portion: &Portion) -> &'static str {
    if movement.status == "cancelled" {
        "restored"
    } else if movement.destination_id == Some(portion.chamber_id) {
        "moved"
    } else {
        "remainder"
    }
}
