use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Chamber};

#[laravel::query]
pub struct Filters {
    at: Timestamp,
    #[validate(min_value(1))]
    after: Option<i64>,
    #[default]
    include_archived: bool,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut data = db::query!(
        "SELECT jsonb_build_object('id', s.id, 'source_id', s.source_id, 'entity_key', s.entity_key,
            'metric', s.metric, 'name', s.name, 'archived_at', s.archived_at,
            'mapping_revision_id', m.id, 'mapping_revision', m.revision,
            'interval_id', i.id, 'position', i.position, 'certainty', i.certainty,
            'starts_at', i.starts_at, 'ends_at', i.ends_at, 'evidence_note', i.evidence_note)
         FROM sensors s JOIN LATERAL (
            SELECT id, revision FROM sensor_mapping_revisions WHERE sensor_id = s.id AND sealed_at IS NOT NULL
            ORDER BY revision DESC LIMIT 1
         ) m ON true JOIN effective_sensor_locations i ON i.revision_id = m.id
         WHERE i.chamber_id = {chamber.id} AND (i.starts_at IS NULL OR i.starts_at <= {filters.at})
            AND (i.ends_at IS NULL OR i.ends_at > {filters.at})
            AND ({filters.include_archived} OR s.archived_at IS NULL)
            AND ({filters.after}::bigint IS NULL OR s.id > {filters.after})
         ORDER BY s.id LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = data.len() > filters.limit as usize;
    data.truncate(filters.limit as usize);
    let next_after = more.then(|| data.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(Json(
        json!({"chamber_id": chamber.id, "at": filters.at, "data": data, "next_after": next_after}),
    ))
}
