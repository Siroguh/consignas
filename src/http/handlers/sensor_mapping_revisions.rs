use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::actions::sensor_mappings::{self, Certainty, Interval, Revision};
use crate::models::{ApiToken, CataloguePolicy, Sensor};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i32>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', id, 'sensor_id', sensor_id, 'revision', revision,
            'previous_id', previous_id, 'actor_id', actor_id, 'recorded_at', recorded_at, 'reason', reason)
         FROM sensor_mapping_revisions WHERE sensor_id = {sensor.id} AND sealed_at IS NOT NULL
            AND ({filters.before}::integer IS NULL OR revision < {filters.before})
         ORDER BY revision DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_before = more
        .then(|| data.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(Json(json!({"data": data, "next_before": next_before})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params((sensor, revision)): Params<(i64, i32)>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let id = db::query!(
        "SELECT id FROM sensor_mapping_revisions WHERE sensor_id = {sensor} AND revision = {revision} AND sealed_at IS NOT NULL"
    ).scalar::<i64>().await?.or_abort(404)?;
    snapshot(sensor, id).await.map(Json)
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreMapping {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
    #[validate(max_items(1000))]
    intervals: Vec<MappingInterval>,
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct MappingInterval {
    #[validate(min_value(1))]
    chamber_id: i64,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
    #[validate(min_value(1))]
    position: i32,
    certainty: Certainty,
    #[validate(required, max_length(4096))]
    evidence_note: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Valid(input): Valid<StoreMapping>,
) -> laravel::Result<Json<Value>> {
    let revision = Revision {
        command_id: input.command_id,
        expected_revision: input.expected_revision,
        reason: input.reason,
        intervals: input
            .intervals
            .into_iter()
            .map(|interval| Interval {
                chamber_id: interval.chamber_id,
                starts_at: interval.starts_at,
                ends_at: interval.ends_at,
                position: interval.position,
                certainty: interval.certainty,
                evidence_note: interval.evidence_note,
            })
            .collect(),
    };
    let id = sensor_mappings::publish(sensor.id, token.actor_id, &revision).await?;
    snapshot(sensor.id, id).await.map(Json)
}

async fn snapshot(sensor: i64, id: i64) -> laravel::Result<Value> {
    db::query!(
        "SELECT jsonb_build_object('id', m.id, 'sensor_id', m.sensor_id, 'revision', m.revision,
            'previous_id', m.previous_id, 'command_id', m.command_id, 'actor_id', m.actor_id,
            'recorded_at', m.recorded_at, 'reason', m.reason, 'sealed_at', m.sealed_at,
            'intervals', COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.starts_at NULLS FIRST, i.id)
                FROM sensor_mapping_intervals i WHERE i.revision_id = m.id), '[]'::jsonb))
         FROM sensor_mapping_revisions m WHERE m.id = {id} AND m.sensor_id = {sensor} AND m.sealed_at IS NOT NULL"
    )
    .scalar::<Value>()
    .await?
    .or_abort(404)
}
