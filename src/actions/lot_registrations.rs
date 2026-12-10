use std::collections::{BTreeMap, BTreeSet};

use laravel::{
    db,
    prelude::*,
    str::{self, Uuid},
    time::civil::Date,
    validation::invalid,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{chamber_control as control, lot_intakes, production, production_commands as commands};

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[validate(max_length(255))]
    pub code: Option<String>,
    pub quantity: Option<String>,
    pub received_on: Option<Date>,
    #[validate(min_value(1))]
    pub destination_id: Option<i64>,
    #[serde(default)]
    pub current_confirmed: bool,
    #[serde(default)]
    #[validate(max_items(999))]
    pub movements: Vec<Movement>,
    #[serde(default)]
    #[validate(max_items(1000))]
    pub gaps: Vec<Gap>,
    #[validate(max_length(10000))]
    pub pending: Option<String>,
}

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Movement {
    pub input: Option<String>,
    pub quantity: Option<String>,
    #[validate(min_value(1))]
    pub destination_id: Option<i64>,
    pub occurred_on: Option<Date>,
    #[serde(default)]
    pub position_confirmation: bool,
}

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    pub from: Date,
    pub to: Date,
}

#[derive(Deserialize, Serialize)]
pub struct Save {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
    pub document: Document,
}

pub async fn save(id: Option<i64>, actor: i64, input: &Save) -> laravel::Result<Value> {
    validate(&input.document)?;
    if input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || input.expected_revision < 0
        || input.expected_revision == i32::MAX
    {
        return Err(laravel::abort(422));
    }
    db::transaction(async |_| {
        db::query!("SELECT pg_advisory_xact_lock(hashtextextended({input.command_id}::text,0))").statement().await?;
        if let Some(stored)=db::query!("SELECT registration_id,revision,actor_id,reason,content FROM lot_registration_revisions WHERE command_id={input.command_id}")
            .select_one_as::<Saved>().await? {
            if id.is_none() != (stored.revision==1) || id.is_some_and(|id|id!=stored.registration_id) || stored.revision!=input.expected_revision+1
                || stored.actor_id!=actor || stored.reason!=input.reason || stored.content!=json!(input.document) {
                return Err(laravel::abort(409));
            }
            return saved_revision(stored.registration_id,stored.revision).await;
        }
        let now=laravel::now();
        let id=match id {
            Some(id)=>{
                db::query!("SELECT id FROM lot_registrations WHERE id={id} FOR UPDATE").scalar::<i64>().await?.or_abort(404)?;
                if db::query!("SELECT EXISTS(SELECT 1 FROM lot_registration_publications WHERE registration_id={id})").scalar::<bool>().await?.unwrap_or(true) {
                    invalid!(document => "This registration is published. Correct its lot, route or history knowledge instead.");
                }
                id
            },
            None=>db::query!("INSERT INTO lot_registrations(created_at,actor_id) VALUES({now},{actor}) RETURNING id").insert_returning_id().await?.or_abort(500)?,
        };
        let current=db::query!("SELECT COALESCE(max(revision),0) FROM lot_registration_revisions WHERE registration_id={id}").scalar::<i32>().await?.unwrap_or(0);
        if current!=input.expected_revision {return Err(laravel::abort(409));}
        let next=current+1;
        let content=json!(input.document);
        db::query!("INSERT INTO lot_registration_revisions(registration_id,revision,command_id,actor_id,recorded_at,reason,content)
            VALUES({id},{next},{input.command_id},{actor},{now},{input.reason},{content})").insert().await?;
        saved_revision(id,next).await
    }).await
}

async fn saved_revision(id: i64, revision: i32) -> laravel::Result<Value> {
    db::query!(
        "SELECT to_jsonb(r) || jsonb_build_object('lot_id',NULL,'status','pending')
        FROM lot_registration_revisions r WHERE registration_id={id} AND revision={revision}"
    )
    .scalar::<Value>()
    .await?
    .or_abort(404)
}

pub async fn revision(id: i64, revision: i32) -> laravel::Result<Value> {
    db::query!("SELECT to_jsonb(r) || jsonb_build_object('lot_id',p.lot_id,'status',CASE WHEN p.lot_id IS NULL THEN 'pending' ELSE 'published' END)
        FROM lot_registration_revisions r LEFT JOIN lot_registration_publications p ON p.registration_id=r.registration_id
        WHERE r.registration_id={id} AND r.revision={revision}").scalar::<Value>().await?.or_abort(404)
}

pub async fn show(id: i64) -> laravel::Result<Value> {
    let current = db::query!("SELECT max(revision) FROM lot_registration_revisions WHERE registration_id={id}")
        .scalar::<Option<i32>>()
        .await?
        .flatten()
        .or_abort(404)?;
    revision(id, current).await
}

pub async fn publish(id: i64, actor: i64, key: Uuid, expected: i32, reason: &str) -> laravel::Result<Value> {
    let payload = json!({"registration_id":id,"actor_id":actor,"expected_revision":expected,"reason":reason});
    db::transaction(async |_| {
        if let Some(receipt)=commands::replay(key,&payload).await? {return Ok(receipt);}
        db::query!("SELECT id FROM lot_registrations WHERE id={id} FOR UPDATE").scalar::<i64>().await?.or_abort(404)?;
        let saved=show(id).await?;
        if saved["revision"]!=expected || !saved["lot_id"].is_null() {return Err(laravel::abort(409));}
        let document:Document=serde_json::from_value(saved["content"].clone())?;
        validate(&document)?;
        if !document.current_confirmed {invalid!(current_confirmed => "Confirm the current distribution before publishing. The incomplete record remains saved.");}
        let code=document.code.as_ref().or_abort(422)?;
        let quantity=document.quantity.as_ref().or_abort(422)?;
        let on=document.received_on.or_abort(422)?;
        let destination=document.destination_id.or_abort(422)?;
        let mut chambers=BTreeSet::from([lot_intakes::initial_chamber().await?,destination]);
        for movement in &document.movements {chambers.insert(movement.destination_id.or_abort(422)?);}
        for chamber in &chambers {control::lock(*chamber).await?;}
        let today=commands::today()?;
        for chamber in &chambers {control::sync(*chamber,today,actor,"synchronized",None).await?;}
        let command=commands::begin(key,actor,"register_history",today,reason,&payload).await?;
        db::query!("SELECT set_config('consignas.defer_control','on',true)").statement().await?;
        let receipt=lot_intakes::receive(actor,&lot_intakes::Reception {
            command_id:str::uuid(),code:code.clone(),quantity:quantity.clone(),occurred_on:on,destination_id:destination,
            reason:reason.into(),created_on:None,chamber_id:None,unit:None,
        }).await?;
        let lot=receipt["lot_id"].as_i64().or_abort(500)?;
        let mut portions=BTreeMap::from([("intake".to_owned(),receipt["portion_id"].as_i64().or_abort(500)?)]);
        let mut movements=Vec::new();
        for (index,movement) in document.movements.iter().enumerate() {
            let input=movement.input.as_deref().or_abort(422)?;
            let portion=*portions.get(input).or_abort(422)?;
            let on=movement.occurred_on.or_abort(422)?;
            if movement.position_confirmation && !document.gaps.iter().any(|gap|gap.to==on) {
                invalid!(gaps => "A position confirmation needs an explicit preceding history gap ending on its observation date.");
            }
            let definition=production::Movement {command_id:str::uuid(),quantity:movement.quantity.clone().or_abort(422)?,
                destination_id:movement.destination_id.or_abort(422)?,occurred_on:on,next_reference_lot_id:None,reason:reason.into()};
            let moved=production::move_declared(portion,actor,&definition,movement.position_confirmation).await?;
            portions.remove(input);
            for (branch,field) in [("moved","moved_portion_id"),("remainder","remainder_portion_id")] {
                if let Some(portion)=moved[field].as_i64() {portions.insert(format!("{}:{branch}",index+1),portion);}
            }
            movements.push(moved);
        }
        super::lot_history::record(lot,actor,str::uuid(),0,&document.gaps,reason).await?;
        db::query!("SELECT set_config('consignas.defer_control','off',true)").statement().await?;
        let mut setpoints=Vec::new();
        for chamber in &chambers {
            production::reselect_automatic(*chamber,today,actor,command,"reference_replaced").await?;
            setpoints.push(control::sync(*chamber,today,actor,"historical_registration",Some(command)).await?);
        }
        let revision=saved["id"].as_i64().or_abort(500)?;
        db::query!("INSERT INTO lot_registration_publications(registration_id,revision_id,lot_id,command_id)
            VALUES({id},{revision},{lot},{command})").insert().await?;
        commands::seal(command,json!({"operation_id":command,"registration_id":id,"lot_id":lot,"intake":lot_intakes::snapshot(lot).await?,
            "movements":movements,"setpoints":setpoints,"current_confirmed":true,"gaps":document.gaps})).await
    }).await
}

fn validate(document: &Document) -> laravel::Result<()> {
    if document
        .code
        .as_ref()
        .is_some_and(|code| code.trim().is_empty() || code.len() > 255)
        || document
            .received_on
            .is_some_and(|date| date.year() < 1 || date > commands::today().unwrap_or(date))
        || document.pending.as_ref().is_some_and(|text| text.len() > 10000)
        || document.movements.len() > 999
        || document.gaps.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    if let Some(quantity) = &document.quantity {
        production::quantity(quantity)?;
    }
    for movement in &document.movements {
        if let Some(quantity) = &movement.quantity {
            production::quantity(quantity)?;
        }
        if movement
            .occurred_on
            .is_some_and(|on| on.year() < 1 || on > commands::today().unwrap_or(on))
        {
            return Err(laravel::abort(422));
        }
    }
    for gap in &document.gaps {
        if gap.from >= gap.to || gap.from.year() < 1 || gap.to > commands::today()? {
            invalid!(gaps => "Use a past, non-empty history gap with an exclusive end date.");
        }
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Saved {
    registration_id: i64,
    revision: i32,
    actor_id: i64,
    reason: String,
    #[db(json)]
    content: Value,
}
