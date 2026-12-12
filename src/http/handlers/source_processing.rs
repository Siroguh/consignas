use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{ApiToken, CataloguePolicy, Source};

pub async fn show(Authenticated(token): Authenticated<ApiToken>, source: Source) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let status = db::query!(
        "SELECT jsonb_build_object(
            'reading_storage',(SELECT to_jsonb(p) FROM source_reading_storage p WHERE p.source_id={source.id}),
            'retained_backfill',(SELECT jsonb_build_object('batches',count(*),'items',COALESCE(sum(item_count),0),
                'last_received_at',max(received_at)) FROM ingestion_batches
                WHERE source_id={source.id} AND receipt->>'window_backfill'='true'),
            'five_minute_sensors',COALESCE((SELECT jsonb_agg(row) FROM (
                SELECT s.id AS sensor_id,count(w.id) AS window_count,min(w.starts_at) AS first_window,
                    max(w.starts_at) AS last_window,max(w.generated_at) AS last_received_summary
                FROM sensors s JOIN sensor_reading_windows w ON w.sensor_id=s.id
                WHERE s.source_id={source.id} GROUP BY s.id ORDER BY s.id) row),'[]'::jsonb),
            'batches_by_state', COALESCE((SELECT jsonb_object_agg(state, amount) FROM (
                SELECT w.state, count(*) AS amount FROM ingestion_work w JOIN ingestion_batches b ON b.id = w.batch_id
                WHERE b.source_id = {source.id} GROUP BY w.state
            ) states), '{{}}'::jsonb),
            'quarantined_items', (SELECT count(*) FROM ingestion_batch_items WHERE source_id = {source.id} AND disposition = 'quarantined'),
            'batch_key_conflicts', (SELECT count(*) FROM ingestion_conflicts c JOIN ingestion_batches b ON b.id = c.batch_id
                WHERE b.source_id = {source.id}),
            'recovery_conflicts', (SELECT count(*) FROM recovery_conflicts c JOIN recovery_receipts r ON r.id = c.receipt_id WHERE r.source_id = {source.id}),
            'last_capture_event', (SELECT to_jsonb(e) FROM capture_events e WHERE e.source_id = {source.id} ORDER BY id DESC LIMIT 1),
            'history_checkpoints', COALESCE((SELECT jsonb_agg(row) FROM (
                SELECT DISTINCT ON(h.sensor_id) h.sensor_id,h.import_key,h.requested_from,h.requested_to,
                    p.id AS page_id,p.sequence,p.cursor_after,p.completed,p.coverage_note,p.sealed_at
                FROM history_imports h JOIN history_pages p ON p.import_id = h.id
                WHERE h.source_id = {source.id} AND p.sealed_at IS NOT NULL ORDER BY h.sensor_id,h.id DESC,p.sequence DESC
            ) row),'[]'::jsonb))"
    ).scalar::<Value>().await?.or_abort(500)?;
    Ok(Json(json!({"source_id": source.id, "status": status})))
}
