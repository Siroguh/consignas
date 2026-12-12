use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Sensor};

#[laravel::query]
pub struct Filters {
    received_from: Timestamp,
    received_to: Timestamp,
    #[validate(min_value(1))]
    after: Option<i64>,
    #[validate(min_value(1))]
    reading_id: Option<i64>,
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
    if filters.received_from >= filters.received_to
        || filters.received_from.as_nanosecond() % 1000 != 0
        || filters.received_to.as_nanosecond() % 1000 != 0
    {
        return Err(laravel::abort(400));
    }
    let storage_mode = crate::actions::reading_windows::mode(sensor.source_id).await?;
    if storage_mode.is_some() {
        return Ok(Json(json!({"data":[],"next_after":null,"time_basis":"received_at",
            "storage_mode":storage_mode,"raw_scope":"none",
            "summaries_url":format!("/api/sensors/{}/reading-windows",sensor.id)})));
    }
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('reading_id', r.id, 'variant_id', v.id, 'sensor_id', r.sensor_id,
            'source_id', r.source_id, 'source_epoch_id', r.source_epoch_id,
            'namespace', r.identity_namespace, 'event_key', r.source_event_key,
            'raw_state', v.raw_state, 'raw_unit', v.raw_unit, 'source_timestamp', v.source_timestamp,
            'observed_at', v.observed_at, 'received_at', v.received_at,
            'payload_sha256', encode(v.payload_sha256, 'hex'), 'canonicalization_version', v.canonicalization_version,
            'conflicted', (SELECT count(*) > 1 FROM reading_variants other WHERE other.reading_id = r.id),
            'variant_count',(SELECT count(*) FROM reading_variants other WHERE other.reading_id = r.id),
            'effective_conflicted',(SELECT count(*) > 1 FROM reading_variants other LEFT JOIN LATERAL (
                SELECT excluded FROM observation_versions WHERE variant_id = other.id ORDER BY revision DESC LIMIT 1) reviewed ON true
                WHERE other.reading_id = r.id AND NOT COALESCE(reviewed.excluded,false)),
            'identity_resolution',(SELECT (to_jsonb(d)-'command_payload') FROM effective_report_identity_resolutions d
                WHERE d.duplicate_reading_id = r.id AND d.decision = 'equivalent'),
            'observation', CASE WHEN o.id IS NULL THEN NULL ELSE jsonb_build_object(
                'id', o.id, 'revision', o.revision, 'value_status', o.value_status,
                'numeric_value', o.numeric_value::text, 'unit', o.unit, 'observed_at', o.observed_at,
                'normalizer_version', o.normalizer_version, 'parse_error', o.parse_error,
                'quality',o.quality,'excluded',o.excluded,'actor_id',o.actor_id,'reason',o.reason,'recorded_at',o.recorded_at) END,
            'first_batch_processing', jsonb_build_object('batch_id', w.batch_id, 'state', w.state,
                'attempts', w.attempts, 'last_error', w.last_error))
         FROM readings r JOIN reading_variants v ON v.reading_id = r.id
         JOIN ingestion_work w ON w.batch_id = v.first_batch_id
         LEFT JOIN LATERAL (SELECT * FROM observation_versions WHERE variant_id = v.id ORDER BY revision DESC LIMIT 1) o ON true
         WHERE r.sensor_id = {sensor.id} AND v.received_at >= {filters.received_from} AND v.received_at < {filters.received_to}
             AND ({filters.reading_id}::bigint IS NULL OR r.id = {filters.reading_id})
            AND ({filters.after}::bigint IS NULL OR v.id > {filters.after}) ORDER BY v.id LIMIT {take}"
    ).select_as::<Value>().await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_after = more
        .then(|| data.last().and_then(|row| row["variant_id"].as_i64()))
        .flatten();
    Ok(Json(
        json!({"data": data, "next_after": next_after, "time_basis": "received_at",
            "storage_mode":storage_mode,"raw_scope":"all_reports",
            "summaries_url":format!("/api/sensors/{}/reading-windows",sensor.id)}),
    ))
}
