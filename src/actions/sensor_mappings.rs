use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
    pub intervals: Vec<Interval>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub chamber_id: i64,
    pub starts_at: Timestamp,
    pub ends_at: Option<Timestamp>,
    pub position: i32,
    pub certainty: Certainty,
    pub evidence_note: String,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    Recorded,
    Confirmed,
    Uncertain,
}

pub async fn publish(sensor: i64, actor: i64, input: &Revision) -> laravel::Result<i64> {
    validate(input)?;
    let payload = json!({"actor_id": actor, "revision": input});
    db::transaction(async |_| {
        db::query!("SELECT id FROM sensors WHERE id = {sensor} FOR UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        if let Some(stored) = db::query!(
            "SELECT id, command_payload FROM sensor_mapping_revisions
             WHERE sensor_id = {sensor} AND command_id = {input.command_id} AND sealed_at IS NOT NULL"
        )
        .select_one_as::<StoredCommand>()
        .await?
        {
            if stored.command_payload != payload {
                return Err(laravel::abort(409));
            }
            return Ok(stored.id);
        }
        let previous = db::query!(
            "SELECT id, revision FROM sensor_mapping_revisions
             WHERE sensor_id = {sensor} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1"
        )
        .select_one_as::<Previous>()
        .await?;
        if previous.as_ref().map_or(0, |row| row.revision) != input.expected_revision {
            return Err(laravel::abort(409));
        }
        db::query!("SELECT id FROM actors WHERE id = {actor}")
            .scalar::<i64>()
            .await?
            .or_abort(422)?;
        let chambers: Vec<_> = input.intervals.iter().map(|interval| interval.chamber_id).collect();
        if !chambers.is_empty() {
            let invalid = db::query!(
                "SELECT EXISTS (SELECT 1 FROM jsonb_array_elements_text({chambers}::jsonb) i(id)
                 LEFT JOIN chambers c ON c.id = i.id::bigint WHERE c.id IS NULL OR c.kind = 'terminal')"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(true);
            if invalid {
                return Err(laravel::abort(422));
            }
        }
        let previous_id = previous.map(|row| row.id);
        let revision = input.expected_revision + 1;
        let now = laravel::now();
        let id = db::query!(
            "INSERT INTO sensor_mapping_revisions
                (sensor_id, revision, previous_id, command_id, command_payload, actor_id, recorded_at, reason)
             VALUES ({sensor}, {revision}, {previous_id}, {input.command_id}, {payload}, {actor}, {now}, {input.reason})
             RETURNING id"
        )
        .insert_returning_id()
        .await?
        .or_abort(500)?;
        let intervals = serde_json::to_value(&input.intervals)?;
        db::query!(
            "INSERT INTO sensor_mapping_intervals
                (revision_id, chamber_id, starts_at, ends_at, position, certainty, evidence_note)
             SELECT {id}, i.chamber_id, i.starts_at, i.ends_at, i.position, i.certainty, i.evidence_note
             FROM jsonb_to_recordset({intervals}::jsonb) AS i(
                chamber_id bigint, starts_at timestamptz, ends_at timestamptz,
                position integer, certainty text, evidence_note text) ORDER BY i.starts_at"
        )
        .insert()
        .await?;
        db::query!("UPDATE sensor_mapping_revisions SET sealed_at = {now} WHERE id = {id}")
            .update()
            .await?;
        Ok(id)
    })
    .await
}

#[derive(Debug, db::FromRow, Serialize)]
pub struct Location {
    pub revision_id: i64,
    pub interval_id: Option<i64>,
    pub chamber_id: Option<i64>,
    pub position: Option<i32>,
    pub certainty: Option<String>,
    pub evidence_note: Option<String>,
}

pub async fn locate(observation: i64, revision: i64) -> laravel::Result<Location> {
    db::query!(
        "SELECT m.id AS revision_id, i.id AS interval_id, i.chamber_id, i.position, i.certainty, i.evidence_note
         FROM observation_versions o JOIN readings r ON r.id = o.reading_id
         JOIN sensor_mapping_revisions m ON m.sensor_id = r.sensor_id AND m.id = {revision} AND m.sealed_at IS NOT NULL
         LEFT JOIN effective_sensor_locations i ON i.revision_id = m.id AND o.observed_at IS NOT NULL
            AND (i.starts_at IS NULL OR o.observed_at >= i.starts_at) AND (i.ends_at IS NULL OR o.observed_at < i.ends_at)
         WHERE o.id = {observation}"
    )
    .select_one_as()
    .await?
    .or_abort(404)
}

fn validate(input: &Revision) -> laravel::Result<()> {
    if input.expected_revision < 0
        || input.expected_revision == i32::MAX
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || input.intervals.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    let mut sorted: Vec<_> = input.intervals.iter().collect();
    sorted.sort_by_key(|interval| interval.starts_at);
    for (index, interval) in sorted.iter().enumerate() {
        if interval.chamber_id <= 0
            || interval.position <= 0
            || interval.evidence_note.trim().is_empty()
            || interval.evidence_note.len() > 4096
            || interval.starts_at.as_nanosecond() % 1000 != 0
            || interval
                .ends_at
                .is_some_and(|end| end <= interval.starts_at || end.as_nanosecond() % 1000 != 0)
            || (index > 0 && sorted[index - 1].ends_at.is_none_or(|end| end > interval.starts_at))
        {
            return Err(laravel::abort(422));
        }
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Previous {
    id: i64,
    revision: i32,
}

#[derive(db::FromRow)]
struct StoredCommand {
    id: i64,
    #[db(json)]
    command_payload: Value,
}
