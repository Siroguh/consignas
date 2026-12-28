use crate::{
    actions::conditions,
    models::{ApiToken, Chamber, ProductionPolicy},
};
use laravel::{db, prelude::*};
use serde_json::Value;

pub async fn show(Authenticated(token): Authenticated<ApiToken>, chamber: Chamber) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let through = conditions::closed_at(laravel::now().timestamp().checked_sub(2.minutes())?)?;
    let from = through.checked_sub(24.hours())?;
    let id = chamber.id;
    db::query!("WITH mappings AS (
            SELECT i.*,s.metric,s.id AS sensor_id FROM sensors s JOIN LATERAL (
                SELECT id FROM sensor_mapping_revisions WHERE sensor_id=s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1
            ) r ON true JOIN sensor_mapping_intervals i ON i.revision_id=r.id WHERE i.chamber_id={id}
        ), windows AS (
            SELECT t, CASE WHEN EXISTS(SELECT 1 FROM effective_setpoint_history WHERE chamber_id={id} AND effective_at>t AND effective_at<t+interval '5 minutes'
                    AND (nullif(snapshot->'applied','null'::jsonb) IS DISTINCT FROM h.limits
                        OR (h.limits IS NULL AND snapshot->>'mode'='pending'))) THEN 'unknown'
                WHEN limits IS NULL AND h.pending THEN 'unknown'
                WHEN limits IS NULL THEN 'idle'
                WHEN bool_or(i.certainty<>'uncertain' AND i.complete AND (w.mean<(limits->>(i.metric||'_min'))::numeric OR w.mean>(limits->>(i.metric||'_max'))::numeric)) THEN 'outside'
                WHEN bool_or(w.mean IS NULL OR i.certainty='uncertain' OR NOT i.complete) THEN 'unknown' ELSE 'normal' END AS state
            FROM generate_series({from}::timestamptz,{through}::timestamptz-interval '5 minutes',interval '5 minutes') t
            LEFT JOIN LATERAL (SELECT nullif(snapshot->'applied','null'::jsonb) AS limits,snapshot->>'mode'='pending' AS pending FROM effective_setpoint_history WHERE chamber_id={id} AND effective_at<=t ORDER BY effective_at DESC,revision DESC LIMIT 1) h ON true
            LEFT JOIN LATERAL (SELECT m.*,(m.starts_at IS NULL OR m.starts_at<=t) AND (m.ends_at IS NULL OR m.ends_at>=t+interval '5 minutes') AS complete
                FROM mappings m WHERE (m.starts_at IS NULL OR m.starts_at<t+interval '5 minutes') AND (m.ends_at IS NULL OR m.ends_at>t)) i ON true
            LEFT JOIN sensor_reading_window_values w ON w.sensor_id=i.sensor_id AND w.starts_at=t
            GROUP BY t,limits,h.pending)
        SELECT jsonb_build_object('chamber_id',{id}::bigint,'through',{through}::timestamptz,'basis','effective_setpoint',
            'status',(array_agg(state ORDER BY t DESC))[1],'outside_minutes_24h',5*count(*) FILTER(WHERE state='outside'),
            'unknown_minutes_24h',5*count(*) FILTER(WHERE state='unknown'),
            'measured_minutes_24h',5*count(*) FILTER(WHERE state IN ('outside','normal')),
            'active_alerts',(SELECT count(*) FROM alerts WHERE chamber_id={id} AND active AND NOT withdrawn),
            'processing',(SELECT jsonb_build_object('evaluated_through',evaluated_through,'last_error',last_error,'pending_input_changes',input_version>evaluated_generation) FROM deviation_work WHERE chamber_id={id})) FROM windows")
        .scalar::<Value>().await?.or_abort(500).map(Json)
}
