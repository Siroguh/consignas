use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::Chamber;

#[derive(Serialize)]
pub struct Registration {
    pub command_id: Uuid,
    pub code: String,
    pub name: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Rename {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub name: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Command {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
}

pub async fn register(actor: i64, input: &Registration) -> laravel::Result<Value> {
    validate_name_and_reason(&input.name, &input.reason)?;
    if input.code.trim().is_empty() || input.code.chars().count() > 255 {
        invalid!(code => "A code of at most 255 characters is required.");
    }
    if !matches!(input.kind.as_str(), "chamber" | "storage") {
        invalid!(kind => "Choose a chamber or storage location.");
    }
    let payload = json!({"actor_id": actor, "operation": "created", "input": input});
    db::transaction(async |_| {
        if let Some(result) = replay(input.command_id, &payload).await? {
            return Ok(result);
        }
        db::query!("SELECT pg_advisory_xact_lock(hashtextextended({input.code}::text, 94319))")
            .statement()
            .await?;
        if Chamber::query().filter(Chamber::code.eq(&input.code)).exists().await? {
            return Err(laravel::abort(409));
        }
        let chamber = create!(Chamber {
            code: &input.code,
            name: &input.name,
            kind: &input.kind,
            catalogue_revision: 1,
        })
        .await?;
        record(
            actor,
            input.command_id,
            &input.reason,
            &payload,
            None,
            &chamber,
            "created",
        )
        .await
    })
    .await
}

pub async fn rename(chamber: i64, actor: i64, input: &Rename) -> laravel::Result<Value> {
    validate_name_and_reason(&input.name, &input.reason)?;
    if !(0..i32::MAX).contains(&input.expected_revision) {
        invalid!(expected_revision => "Use the current catalogue revision.");
    }
    let payload = json!({"chamber_id": chamber, "actor_id": actor, "operation": "renamed", "input": input});
    db::transaction(async |_| {
        if let Some(result) = replay(input.command_id, &payload).await? {
            return Ok(result);
        }
        db::query!("SELECT id FROM chambers WHERE id = {chamber} FOR NO KEY UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        let mut chamber = Chamber::find_or_fail(chamber).await?;
        if chamber.kind == "terminal" || chamber.catalogue_revision != input.expected_revision {
            return Err(laravel::abort(409));
        }
        let before = serde_json::to_value(&chamber)?;
        let next = chamber.catalogue_revision + 1;
        update!(chamber {
            name: &input.name,
            catalogue_revision: next,
        })
        .await?;
        record(
            actor,
            input.command_id,
            &input.reason,
            &payload,
            Some(before),
            &chamber,
            "renamed",
        )
        .await
    })
    .await
}

pub async fn archive(chamber: i64, actor: i64, input: &Command) -> laravel::Result<Value> {
    set_archived(chamber, actor, input, true).await
}

pub async fn restore(chamber: i64, actor: i64, input: &Command) -> laravel::Result<Value> {
    set_archived(chamber, actor, input, false).await
}

async fn set_archived(chamber: i64, actor: i64, input: &Command, archived: bool) -> laravel::Result<Value> {
    validate_reason(&input.reason)?;
    if !(0..i32::MAX).contains(&input.expected_revision) {
        invalid!(expected_revision => "Use the current catalogue revision.");
    }
    let operation = if archived { "archived" } else { "restored" };
    let payload = json!({"chamber_id": chamber, "actor_id": actor, "operation": operation, "input": input});
    db::transaction(async |_| {
        if let Some(result) = replay(input.command_id, &payload).await? {
            return Ok(result);
        }
        db::query!("SELECT id FROM chambers WHERE id = {chamber} FOR NO KEY UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        let mut chamber = Chamber::find_or_fail(chamber).await?;
        if chamber.kind == "terminal"
            || chamber.catalogue_revision != input.expected_revision
            || chamber.archived_at.is_some() == archived
        {
            return Err(laravel::abort(409));
        }
        if archived {
            if crate::actions::lot_intakes::blocks_archive(chamber.id).await? {
                return Err(laravel::abort(409));
            }
            let occupied = db::query!(
                "SELECT EXISTS(SELECT 1 FROM lot_portions p WHERE p.chamber_id = {chamber.id}
                    AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id))
                    OR EXISTS(SELECT 1 FROM chamber_controls WHERE chamber_id = {chamber.id}
                        AND (reference_lot_id IS NOT NULL OR active_manual_id IS NOT NULL))"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(true);
            if occupied {
                return Err(laravel::abort(409));
            }
        }
        let before = serde_json::to_value(&chamber)?;
        let next = chamber.catalogue_revision + 1;
        let archived_at = archived.then(|| laravel::now().timestamp());
        update!(chamber {
            archived_at,
            catalogue_revision: next,
        })
        .await?;
        chamber.refresh().await?;
        record(
            actor,
            input.command_id,
            &input.reason,
            &payload,
            Some(before),
            &chamber,
            operation,
        )
        .await
    })
    .await
}

fn validate_name_and_reason(name: &str, reason: &str) -> laravel::Result<()> {
    if name.trim().is_empty() || name.chars().count() > 255 {
        invalid!(name => "A name of at most 255 characters is required.");
    }
    validate_reason(reason)
}

fn validate_reason(reason: &str) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 4096 {
        invalid!(reason => "A reason of at most 4096 characters is required.");
    }
    Ok(())
}

async fn replay(command: Uuid, payload: &Value) -> laravel::Result<Option<Value>> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended({command}::text, 94318))")
        .statement()
        .await?;
    let stored = db::query!("SELECT command_payload, after_state FROM chamber_changes WHERE command_id = {command}")
        .select_one_as::<StoredCommand>()
        .await?;
    match stored {
        Some(stored) if stored.command_payload == *payload => Ok(Some(stored.after_state)),
        Some(_) => Err(laravel::abort(409)),
        None => Ok(None),
    }
}

async fn record(
    actor: i64,
    command: Uuid,
    reason: &str,
    payload: &Value,
    before: Option<Value>,
    chamber: &Chamber,
    operation: &str,
) -> laravel::Result<Value> {
    let now = laravel::now();
    let after = serde_json::to_value(chamber)?;
    db::query!(
        "INSERT INTO chamber_changes(chamber_id, revision, command_id, command_payload,
            actor_id, recorded_at, reason, operation, before_state, after_state)
         VALUES ({chamber.id}, {chamber.catalogue_revision}, {command}, {payload},
            {actor}, {now}, {reason}, {operation}, {before}, {after})"
    )
    .insert()
    .await?;
    Ok(after)
}

#[derive(db::FromRow)]
struct StoredCommand {
    #[db(json)]
    command_payload: Value,
    #[db(json)]
    after_state: Value,
}
