use std::collections::HashSet;

use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::sensor_mappings::{self, Certainty, Interval, Revision};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentImport {
    pub format_version: u32,
    pub exported_at: Timestamp,
    pub origin: String,
    pub source_url: String,
    pub assignments: Vec<Assignment>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub id: Uuid,
    pub chamber_code: String,
    pub entity_key: String,
    pub metric: String,
    pub position: i32,
    pub starts_at_ms: i64,
    pub history_from_ms: i64,
}

pub async fn import(source: i64, actor: i64, input: &AssignmentImport) -> laravel::Result<Vec<i64>> {
    validate(input)?;
    db::transaction(async |_| {
        db::query!("SELECT id FROM sources WHERE id = {source} AND archived_at IS NULL FOR UPDATE")
            .scalar::<i64>().await?.or_abort(404)?;
        let mut assignments: Vec<_> = input.assignments.iter().collect();
        assignments.sort_by_key(|assignment| &assignment.entity_key);
        let mut revisions = Vec::with_capacity(assignments.len());
        for assignment in assignments {
            let chamber = db::query!(
                "SELECT id FROM chambers WHERE code = {assignment.chamber_code} AND kind <> 'terminal'"
            ).scalar::<i64>().await?.or_abort(422)?;
            db::query!(
                "INSERT INTO sensors(source_id, entity_key, name, metric)
                 VALUES ({source}, {assignment.entity_key}, {assignment.entity_key}, {assignment.metric})
                 ON CONFLICT (source_id, entity_key) DO NOTHING"
            ).insert().await?;
            let sensor = db::query!(
                "SELECT id FROM sensors WHERE source_id = {source} AND entity_key = {assignment.entity_key}
                 AND metric = {assignment.metric} AND archived_at IS NULL"
            ).scalar::<i64>().await?.or_abort(409)?;
            let evidence = json!({
                "origin": input.origin,
                "exported_at": input.exported_at,
                "source_url": input.source_url,
                "assignment": assignment,
                "basis": "Recorded configuration, not physical installation evidence; history_from_ms does not establish location.",
            });
            let revision = Revision {
                command_id: assignment.id,
                expected_revision: 0,
                reason: "Import of the previous application's sensor assignment".into(),
                intervals: vec![Interval {
                    chamber_id: chamber,
                    starts_at: Timestamp::from_millisecond(assignment.starts_at_ms)?,
                    ends_at: None,
                    position: assignment.position,
                    certainty: Certainty::Recorded,
                    evidence_note: serde_json::to_string(&evidence)?,
                }],
            };
            revisions.push(sensor_mappings::publish(sensor, actor, &revision).await?);
        }
        Ok(revisions)
    }).await
}

fn validate(input: &AssignmentImport) -> laravel::Result<()> {
    if input.format_version != 1
        || input.origin.trim().is_empty()
        || input.origin.len() > 1024
        || input.source_url.trim().is_empty()
        || input.source_url.len() > 1024
        || input.assignments.is_empty()
        || input.assignments.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    let mut entities = HashSet::new();
    let mut identities = HashSet::new();
    for assignment in &input.assignments {
        if !entities.insert(&assignment.entity_key)
            || !identities.insert(assignment.id)
            || !assignment.entity_key.starts_with("sensor.")
            || assignment.entity_key.len() > 255
            || assignment.chamber_code.trim().is_empty()
            || assignment.chamber_code.len() > 255
            || !matches!(assignment.metric.as_str(), "temperature" | "humidity")
            || assignment.position <= 0
            || assignment.starts_at_ms < 0
            || assignment.history_from_ms < 0
            || assignment.history_from_ms > assignment.starts_at_ms
            || assignment.starts_at_ms > input.exported_at.as_millisecond()
        {
            return Err(laravel::abort(422));
        }
    }
    Ok(())
}
