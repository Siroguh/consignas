use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Sensor};

pub async fn show(Authenticated(token): Authenticated<ApiToken>, sensor: Sensor) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let status = db::query!(
        "WITH variants AS (
            SELECT v.id FROM reading_variants v JOIN readings r ON r.id = v.reading_id WHERE r.sensor_id = {sensor.id}
         ), batches AS (
            SELECT DISTINCT i.batch_id FROM ingestion_batch_items i JOIN readings r ON r.id = i.reading_id
            WHERE r.sensor_id = {sensor.id}
         )
         SELECT jsonb_build_object('readings', (SELECT count(*) FROM readings WHERE sensor_id = {sensor.id}),
            'variants', (SELECT count(*) FROM variants),
            'interpreted_variants', (SELECT count(*) FROM variants v WHERE EXISTS (
                SELECT 1 FROM observation_versions o WHERE o.variant_id = v.id)),
            'batches_by_state', COALESCE((SELECT jsonb_object_agg(state, amount) FROM (
                SELECT w.state, count(*) AS amount FROM ingestion_work w JOIN batches b ON b.batch_id = w.batch_id GROUP BY w.state
            ) states), '{{}}'::jsonb))"
    ).scalar::<Value>().await?.or_abort(500)?;
    Ok(Json(json!({"sensor_id": sensor.id, "status": status})))
}
