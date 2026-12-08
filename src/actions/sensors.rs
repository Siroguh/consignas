use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::Sensor;

#[derive(Serialize)]
pub struct Registration {
    pub command_id: Uuid,
    pub source_id: i64,
    pub entity_key: String,
    pub metric: String,
    pub name: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Command {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
}

#[derive(Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Change {
    Rename { name: String },
    Archive,
    Restore,
}

pub async fn register(actor: i64, input: &Registration) -> laravel::Result<Value> {
    let payload = json!({"actor_id": actor, "operation": "created", "input": input});
    db::transaction(async |_| {
        let archived = lock_source(input.source_id).await?;
        if let Some(result) = replay(input.source_id, input.command_id, &payload).await? {
            return Ok(result);
        }
        if archived {
            return Err(laravel::abort(409));
        }
        if Sensor::query()
            .filter(Sensor::source_id.eq(input.source_id) & Sensor::entity_key.eq(&input.entity_key))
            .exists()
            .await?
        {
            return Err(laravel::abort(409));
        }
        let sensor = create!(Sensor {
            source_id: input.source_id,
            entity_key: &input.entity_key,
            metric: &input.metric,
            name: &input.name,
            catalogue_revision: 1,
        })
        .await?;
        record(
            actor,
            input.command_id,
            &input.reason,
            &payload,
            None,
            &sensor,
            "created",
        )
        .await
    })
    .await
}

pub async fn change(sensor: i64, actor: i64, command: &Command, change: Change) -> laravel::Result<Value> {
    let source = Sensor::find_or_fail(sensor).await?.source_id;
    let payload = json!({"sensor_id": sensor, "actor_id": actor, "command": command, "change": change});
    db::transaction(async |_| {
        let source_archived = lock_source(source).await?;
        if let Some(result) = replay(source, command.command_id, &payload).await? {
            return Ok(result);
        }
        let mut sensor = Sensor::query()
            .filter(Sensor::id.eq(sensor))
            .lock_for_update()
            .first()
            .await?
            .or_abort(404)?;
        if sensor.catalogue_revision != command.expected_revision || sensor.catalogue_revision == i32::MAX {
            return Err(laravel::abort(409));
        }
        let before = serde_json::to_value(&sensor)?;
        let next = sensor.catalogue_revision + 1;
        let operation = match &change {
            Change::Rename { name } => {
                update!(sensor {
                    name,
                    catalogue_revision: next
                })
                .await?;
                "renamed"
            }
            Change::Archive => {
                if sensor.archived_at.is_some() {
                    return Err(laravel::abort(409));
                }
                update!(sensor {
                    archived_at: laravel::now(),
                    catalogue_revision: next
                })
                .await?;
                "archived"
            }
            Change::Restore => {
                if source_archived || sensor.archived_at.is_none() {
                    return Err(laravel::abort(409));
                }
                update!(sensor {
                    archived_at: None,
                    catalogue_revision: next
                })
                .await?;
                "restored"
            }
        };
        record(
            actor,
            command.command_id,
            &command.reason,
            &payload,
            Some(before),
            &sensor,
            operation,
        )
        .await
    })
    .await
}

async fn lock_source(source: i64) -> laravel::Result<bool> {
    db::query!("SELECT archived_at IS NOT NULL FROM sources WHERE id = {source} FOR UPDATE")
        .scalar::<bool>()
        .await?
        .or_abort(404)
}

async fn replay(source: i64, command: Uuid, payload: &Value) -> laravel::Result<Option<Value>> {
    let stored = db::query!(
        "SELECT command_payload, after_state FROM sensor_changes WHERE source_id = {source} AND command_id = {command}"
    )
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
    sensor: &Sensor,
    operation: &str,
) -> laravel::Result<Value> {
    let now = laravel::now();
    let after = serde_json::to_value(sensor)?;
    db::query!(
        "INSERT INTO sensor_changes(source_id, sensor_id, revision, command_id, command_payload,
            actor_id, recorded_at, reason, operation, before_state, after_state)
         VALUES ({sensor.source_id}, {sensor.id}, {sensor.catalogue_revision}, {command}, {payload},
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
