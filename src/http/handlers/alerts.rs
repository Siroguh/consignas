use crate::models::{ApiToken, ProductionPolicy};
use laravel::time::Timestamp;
use laravel::{db, prelude::*};
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    from: Option<Timestamp>,
    to: Option<Timestamp>,
    chamber_id: Option<i64>,
    lot_id: Option<i64>,
    sensor_id: Option<i64>,
    #[validate(one_of("warning", "error"))]
    severity: Option<String>,
    condition: Option<String>,
    active: Option<bool>,
    #[default]
    withdrawn: bool,
    before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(q): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    if matches!((q.from,q.to),(Some(a),Some(b)) if a>=b) {
        return Err(laravel::abort(422));
    }
    let take = i64::from(q.limit) + 1;
    let mut data=db::query!("SELECT to_jsonb(a)-'details'||jsonb_build_object('title',details->>'title','metric',details->>'metric',
        'incident_id',nullif(a.incident_id,d.incident_id)) FROM alerts a LEFT JOIN incident_deletions d ON d.incident_id=a.incident_id
        WHERE ({q.chamber_id}::bigint IS NULL OR chamber_id={q.chamber_id}) AND ({q.lot_id}::bigint IS NULL OR lot_id={q.lot_id})
        AND ({q.sensor_id}::bigint IS NULL OR sensor_id={q.sensor_id}) AND ({q.severity}::text IS NULL OR severity={q.severity})
        AND ({q.condition}::text IS NULL OR condition={q.condition}) AND ({q.active}::boolean IS NULL OR active={q.active})
        AND ({q.from}::timestamptz IS NULL OR ends_at>{q.from}) AND ({q.to}::timestamptz IS NULL OR starts_at<{q.to})
        AND withdrawn={q.withdrawn} AND ({q.before}::bigint IS NULL OR id<{q.before}) ORDER BY id DESC LIMIT {take}").select_as::<Value>().await?;
    let next = if data.len() > q.limit as usize {
        data.truncate(q.limit as usize);
        data.last().and_then(|v| v["id"].as_i64())
    } else {
        None
    };
    Ok(Json(json!({"data":data,"next_before":next})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    db::query!("SELECT to_jsonb(a) || jsonb_build_object('incident_id',nullif(a.incident_id,d.incident_id),
        'previous_evidence',coalesce((SELECT jsonb_agg(to_jsonb(c) ORDER BY id DESC) FROM alert_corrections c WHERE alert_id=a.id),'[]'::jsonb))
        FROM alerts a LEFT JOIN incident_deletions d ON d.incident_id=a.incident_id WHERE a.id={id}")
        .scalar::<Value>()
        .await?
        .or_abort(404)
        .map(Json)
}
