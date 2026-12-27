use crate::models::{ApiToken, ProductionPolicy};
use laravel::db;
use laravel::prelude::*;
use serde_json::Value;

pub async fn show(Authenticated(token): Authenticated<ApiToken>) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let now = laravel::now().timestamp();
    let today = now.in_tz(crate::actions::plan_stages::TIMEZONE)?.date();
    // Keep global counts, split lots and chamber totals on one PostgreSQL snapshot.
    let snapshot = db::query!(
        "WITH present AS (
            SELECT p.chamber_id, p.lot_id, sum(p.quantity) AS quantity
            FROM lot_portions p JOIN chambers c ON c.id=p.chamber_id
            WHERE c.kind <> 'terminal' AND NOT EXISTS (SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)
            GROUP BY p.chamber_id, p.lot_id
        ), distribution AS (
            SELECT p.chamber_id, sum(p.quantity)::text AS quantity,
                jsonb_agg(jsonb_build_object('id',l.id,'code',l.code,'created_on',l.created_on,
                    'age_days',{today}::date-l.created_on+1,'quantity',p.quantity::text,
                    'intake',CASE WHEN i.chamber_id=p.chamber_id AND (t.lot_id IS NULL OR m.status='cancelled')
                        AND (i.destination_id IS NOT NULL OR EXISTS(SELECT 1 FROM initial_stay(l.id) s WHERE s.movement_id IS NULL))
                        THEN jsonb_build_object('due_on',i.due_on,'destination_id',i.destination_id) END)
                    ORDER BY l.created_on,l.id) AS lots
            FROM present p JOIN effective_lots l ON l.id=p.lot_id
            LEFT JOIN effective_lot_intakes i ON i.lot_id=l.id
            LEFT JOIN lot_intake_transfers t ON t.lot_id=l.id
            LEFT JOIN effective_movements m ON m.movement_id=t.command_id GROUP BY p.chamber_id
        ), readings AS (
            SELECT i.chamber_id, jsonb_agg(jsonb_build_object('id',s.id,'name',s.name,'metric',s.metric,
                'reading',to_jsonb(w)) ORDER BY s.id) AS sensors
            FROM sensors s JOIN LATERAL (SELECT id FROM sensor_mapping_revisions
                WHERE sensor_id=s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            JOIN sensor_mapping_intervals i ON i.revision_id=r.id
            LEFT JOIN LATERAL (SELECT starts_at,ends_at,mean::text,unit,sample_count,numeric_count
                FROM sensor_reading_window_values WHERE sensor_id=s.id AND starts_at <= {now}::timestamptz - interval '5 minutes'
                AND (i.starts_at IS NULL OR starts_at >= i.starts_at) ORDER BY starts_at DESC LIMIT 1) w ON true
            WHERE s.archived_at IS NULL AND (i.starts_at IS NULL OR i.starts_at <= {now})
                AND (i.ends_at IS NULL OR i.ends_at > {now}) GROUP BY i.chamber_id
        ) SELECT jsonb_build_object('as_of',{now}::timestamptz,
            'quantity',(SELECT COALESCE(sum(quantity),0)::text FROM present),
            'lot_count',(SELECT count(DISTINCT lot_id) FROM present),
            'chambers',COALESCE(jsonb_agg(jsonb_build_object('id',c.id,'code',c.code,'name',c.name,'kind',c.kind,
                'quantity',COALESCE(d.quantity,'0'),'lots',COALESCE(d.lots,'[]'::jsonb),
                'state',cc.snapshot,'sensors',COALESCE(r.sensors,'[]'::jsonb)) ORDER BY c.code),'[]'::jsonb))
        FROM chambers c LEFT JOIN distribution d ON d.chamber_id=c.id
        LEFT JOIN readings r ON r.chamber_id=c.id LEFT JOIN chamber_controls cc ON cc.chamber_id=c.id
        WHERE c.kind <> 'terminal' AND (c.archived_at IS NULL OR d.chamber_id IS NOT NULL)"
    ).scalar::<Value>().await?.or_abort(500)?;
    Ok(Json(snapshot))
}
