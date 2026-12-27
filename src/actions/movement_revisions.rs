use std::collections::BTreeMap;

use laravel::db;
use laravel::prelude::*;
use laravel::str::{self, Uuid};
use laravel::time::civil::Date;
use laravel::validation::{Sometimes, invalid};
use serde::Serialize;
use serde_json::{Value, json};

use super::{chamber_control as control, movement_replay as replay, production, production_commands as commands};

#[derive(Serialize)]
pub struct Correction {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub status: String,
    pub destination_id: Option<i64>,
    pub quantity: Option<String>,
    pub occurred_on: Date,
    pub reason: String,
    pub reference_choices: Vec<ReferenceChoice>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub descendants: Vec<Descendant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_changes: Option<Value>,
}

pub struct Patch {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub expected_route_revision: i64,
    pub status: Sometimes<String>,
    pub destination_id: Sometimes<Option<i64>>,
    pub quantity: Sometimes<Option<String>>,
    pub occurred_on: Sometimes<Date>,
    pub reason: String,
    pub reference_choices: Vec<ReferenceChoice>,
    pub descendants: Vec<Descendant>,
    pub reviewed_changes: Option<Value>,
}

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[validate(one_of("corrected", "cancelled"))]
    pub status: String,
    #[validate(min_value(1))]
    pub destination_id: Option<i64>,
    pub quantity: Option<String>,
    pub occurred_on: Date,
}

impl Definition {
    pub fn validate(&self) -> laravel::Result<()> {
        if self.occurred_on.year() < 1 || self.occurred_on > commands::today()? {
            return Err(laravel::abort(422));
        }
        match (self.status.as_str(), self.destination_id, &self.quantity) {
            ("cancelled", None, None) => Ok(()),
            ("corrected", Some(destination), Some(value)) if destination > 0 => {
                production::quantity(value)?;
                Ok(())
            }
            _ => {
                invalid!(status => "Corrections require destination and quantity; cancellation requires both to be null.")
            }
        }
    }
}

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PortionReference {
    #[validate(min_value(1))]
    pub movement_id: i64,
    #[validate(one_of("moved", "remainder", "restored"))]
    pub branch: String,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct Descendant {
    #[validate(min_value(1))]
    pub movement_id: i64,
    #[validate(min_value(0), max_value(2147483646))]
    pub expected_revision: i32,
    pub definition: Definition,
    pub input: Option<PortionReference>,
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

impl Correction {
    pub fn definition(&self) -> Definition {
        Definition {
            status: self.status.clone(),
            destination_id: self.destination_id,
            quantity: self.quantity.clone(),
            occurred_on: self.occurred_on,
        }
    }
}

pub async fn patch(movement: i64, actor: i64, input: Patch) -> laravel::Result<Value> {
    let mut fields = json!({"command_id":input.command_id,"expected_revision":input.expected_revision,
        "expected_route_revision":input.expected_route_revision,"reason":input.reason,
        "reference_choices":input.reference_choices,"descendants":input.descendants});
    if let Some(reviewed) = &input.reviewed_changes {
        fields["reviewed_changes"] = reviewed.clone();
    }
    if let Some(status) = input.status.present() {
        fields["status"] = json!(status);
    }
    if let Some(destination) = input.destination_id.present() {
        fields["destination_id"] = json!(destination);
    }
    if let Some(quantity) = input.quantity.present() {
        fields["quantity"] = json!(quantity);
    }
    if let Some(occurred_on) = input.occurred_on.present() {
        fields["occurred_on"] = json!(occurred_on);
    }
    let payload = json!({"operation":"patch_movement","movement_id":movement,"input":fields});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        if input.status.is_missing() && input.destination_id.is_missing() && input.quantity.is_missing()
            && input.occurred_on.is_missing() && input.descendants.is_empty()
        {
            invalid!(status => "Supply a movement field or descendant correction.");
        }
        let lot = lock(movement).await?;
        let current = db::query!("SELECT movement_id,input_portion_id,command_id,revision_id,revision,status,
            destination_id,quantity::text AS quantity,occurred_on FROM effective_movements WHERE movement_id = {movement}")
            .select_one_as::<replay::Movement>().await?.or_abort(404)?;
        let status = input.status.present().cloned().unwrap_or(current.status);
        let (destination_id, quantity) = if status == "cancelled" {
            (None, None)
        } else {
            (input.destination_id.present().copied().unwrap_or(current.destination_id),
                input.quantity.present().cloned().unwrap_or(current.quantity))
        };
        let correction = Correction {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            expected_route_revision: input.expected_route_revision,
            status,
            destination_id,
            quantity,
            occurred_on: input.occurred_on.present().copied().unwrap_or(current.occurred_on),
            reason: input.reason,
            reference_choices: input.reference_choices,
            descendants: input.descendants,
            reviewed_changes: input.reviewed_changes,
        };
        apply(lot, movement, actor, &correction, &payload, false).await
    }).await
}

async fn lock(movement: i64) -> laravel::Result<i64> {
    let lot = db::query!("SELECT lot_id FROM effective_movements WHERE movement_id = {movement}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    db::query!("SELECT id FROM lots WHERE id = {lot} FOR NO KEY UPDATE")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    Ok(lot)
}

pub(crate) async fn replay_managed(movement: i64, actor: i64, input: &Correction) -> laravel::Result<Value> {
    let payload = json!({"operation":"correct_intake_movement","movement_id":movement,"input":input,
        "reference_policy":"retain-oldest-otherwise-lowest-lot-id"});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(input.command_id, &payload).await? {
            return Ok(receipt);
        }
        let lot = lock(movement).await?;
        db::query!("SELECT lot_id FROM lot_intake_transfers WHERE lot_id = {lot} AND command_id = {movement}")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        apply(lot, movement, actor, input, &payload, true).await
    })
    .await
}

async fn apply(
    lot: i64,
    movement: i64,
    actor: i64,
    input: &Correction,
    payload: &Value,
    automatic: bool,
) -> laravel::Result<Value> {
    input.definition().validate()?;
    if !(0..i32::MAX).contains(&input.expected_revision)
        || input.descendants.len() > 999
        || input.reference_choices.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    let plan = if automatic {
        replay::prepare_managed(lot, movement, input).await?
    } else {
        replay::prepare(lot, movement, input).await?
    };
    if !automatic && plan.steps.len() > 1 {
        let changes = replay::changes(&plan);
        match &input.reviewed_changes {
            None => {
                return Ok(
                    json!({"review_required":true,"changes":changes,"input":payload["input"],"route_revision":replay::route_revision(lot).await?}),
                );
            }
            Some(reviewed) if reviewed == &changes => {}
            _ => return Err(laravel::abort(409)),
        }
    }
    if !automatic {
        let managed = db::query!("SELECT command_id FROM lot_intake_transfers WHERE lot_id = {lot}")
            .scalar::<i64>()
            .await?;
        if plan.steps.iter().any(|step| Some(step.previous.movement_id) == managed) {
            invalid!(movement_id => "Correct the lot intake to change its managed transition.");
        }
    }
    let mut choices = BTreeMap::new();
    for choice in &input.reference_choices {
        if !plan.chambers.contains(&choice.chamber_id) || choices.insert(choice.chamber_id, choice.lot_id).is_some() {
            invalid!(reference_choices => "Choose at most one reference for each affected chamber.");
        }
    }
    let today = commands::today()?;
    for chamber in &plan.chambers {
        control::lock(*chamber).await?;
        if !automatic {
            control::sync(*chamber, today, actor, "synchronized", None).await?;
        }
    }
    let archived_before = archived_stock(lot).await?;
    let root = commands::begin(
        input.command_id,
        actor,
        "correct_movement",
        input.occurred_on,
        &input.reason,
        payload,
    )
    .await?;
    let receipts = write_steps(lot, actor, root, &input.reason, &plan).await?;
    check_stock(lot, &archived_before).await?;
    let mut setpoints = Vec::new();
    for chamber in &plan.chambers {
        if automatic {
            production::reselect_automatic(*chamber, today, actor, root, "reference_replaced").await?;
        } else {
            production::reselect(
                *chamber,
                today,
                actor,
                root,
                choices.get(chamber).copied(),
                "reference_replaced",
            )
            .await?;
        }
        setpoints.push(control::sync(*chamber, today, actor, "movement_corrected", Some(root)).await?);
        db::query!("UPDATE chamber_controls SET last_operation_on = GREATEST(last_operation_on, {today}) WHERE chamber_id = {chamber}").update().await?;
    }
    let mut receipt = receipts.first().cloned().or_abort(500)?;
    receipt["setpoints"] = json!(setpoints);
    receipt["replayed_movements"] = json!(receipts);
    receipt["route_revision"] = json!(replay::route_revision(lot).await?);
    commands::seal(root, receipt).await
}

pub(super) async fn write_steps(
    lot: i64,
    actor: i64,
    root: i64,
    reason: &str,
    plan: &replay::Replay,
) -> laravel::Result<Vec<Value>> {
    let mut rebuilt = BTreeMap::new();
    let mut receipts = Vec::new();
    for step in &plan.steps {
        let command = if receipts.is_empty() {
            root
        } else {
            commands::begin(str::uuid(), actor, "correct_movement", step.definition.occurred_on, reason,
                    &json!({"operation":"replay_movement","root_command_id":root,"movement_id":step.previous.movement_id,"definition":step.definition})).await?
        };
        let source = match &step.input {
            replay::Input::Existing(portion) => portion.id,
            replay::Input::Rebuilt(reference) => *rebuilt
                .get(&(reference.movement_id, reference.branch.to_owned()))
                .or_abort(500)?,
        };
        let previous = &step.previous;
        let definition = &step.definition;
        let revision = previous.revision + 1;
        let quantity = definition
            .quantity
            .as_deref()
            .map(|q| commands::decimal(q, "quantity"))
            .transpose()?;
        let id = db::query!("INSERT INTO movement_revisions(movement_id,revision,previous_id,command_id,status,destination_id,quantity,occurred_on,input_portion_id,root_command_id)
                VALUES ({previous.movement_id},{revision},{previous.revision_id},{command},{definition.status},{definition.destination_id},{quantity},{definition.occurred_on},{source},{root}) RETURNING id")
                .insert_returning_id().await?.or_abort(500)?;
        db::query!(
            "INSERT INTO portion_consumptions(portion_id,command_id)
                SELECT id,{command} FROM lot_portions WHERE (command_id = {previous.command_id} OR id = {source})
                AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id = lot_portions.id)"
        )
        .insert()
        .await?;
        let mut outputs = Vec::new();
        let mut branches = BTreeMap::new();
        for output in &step.outputs {
            let portion = production::output(lot, output.chamber_id, &output.quantity, Some(source), command).await?;
            rebuilt.insert((previous.movement_id, output.branch.to_owned()), portion);
            branches.insert(output.branch, portion);
            outputs.push(portion);
        }
        let receipt = json!({"operation_id":command,"root_command_id":root,"movement_id":previous.movement_id,"revision_id":id,"revision":revision,
                "previous_id":previous.revision_id,"status":definition.status,"lot_id":lot,"input_portion_id":source,"portion_ids":outputs,"branches":branches});
        if command != root {
            commands::seal(command, receipt.clone()).await?;
        }
        receipts.push(receipt);
    }
    if !db::query!("SELECT valid_initial_distribution({lot})")
        .scalar::<bool>()
        .await?
        .or_abort(500)?
    {
        invalid!(occurred_on => "El reparto inicial requiere 15 días en 102 y destinos de tipo cámara.");
    }
    Ok(receipts)
}

pub(super) async fn check_stock(
    lot: i64,
    archived_before: &BTreeMap<i64, laravel::numeric::Decimal>,
) -> laravel::Result<()> {
    db::query!("SELECT validate_lot_route({lot})").statement().await?;
    if archived_stock(lot)
        .await?
        .iter()
        .any(|(chamber, quantity)| archived_before.get(chamber).is_none_or(|old| quantity > old))
    {
        invalid!(destination_id => "Restore the archived chamber before restoring current stock into it.");
    }
    Ok(())
}

pub(super) async fn archived_stock(lot: i64) -> laravel::Result<BTreeMap<i64, laravel::numeric::Decimal>> {
    let rows=db::query!("SELECT p.chamber_id,sum(p.quantity) AS quantity FROM lot_portions p JOIN chambers c ON c.id=p.chamber_id
        WHERE p.lot_id={lot} AND c.archived_at IS NOT NULL AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)
        GROUP BY p.chamber_id").select_as::<(i64,laravel::numeric::Decimal)>().await?;
    Ok(rows.into_iter().collect())
}
