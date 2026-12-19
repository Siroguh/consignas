use crate::models::{ApiToken, ProductionPolicy};
use laravel::{db, prelude::*};
use serde_json::{Value, json};

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i64>,
    #[default = 100]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Query(q): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let take = i64::from(q.limit) + 1;
    let period = db::query!(
        "SELECT jsonb_build_object('from',starts_at,'to',ends_at,'withdrawn',withdrawn) FROM alerts WHERE id={id}"
    )
    .scalar::<Value>()
    .await?
    .or_abort(404)?;
    let mut data=db::query!("SELECT (to_jsonb(w)-'mean'-'minimum'-'maximum'-'value_sum') || jsonb_build_object(
        'mean',w.mean::text,'minimum',w.minimum::text,'maximum',w.maximum::text,'value_sum',w.value_sum::text)
        FROM alerts a JOIN sensors s ON s.metric=a.details->>'metric' AND (a.sensor_id IS NULL OR a.sensor_id=s.id)
        JOIN sensor_reading_window_values w ON w.sensor_id=s.id AND w.starts_at<a.ends_at AND w.starts_at>a.starts_at-interval '5 minutes'
        WHERE a.id={id} AND ({q.before}::bigint IS NULL OR w.id<{q.before}) AND (a.sensor_id=s.id OR EXISTS(
            SELECT 1 FROM sensor_mapping_intervals i WHERE i.chamber_id=a.chamber_id AND i.certainty<>'uncertain'
            AND i.revision_id=(SELECT id FROM sensor_mapping_revisions WHERE sensor_id=s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1)
            AND (i.starts_at IS NULL OR i.starts_at<=w.starts_at) AND (i.ends_at IS NULL OR i.ends_at>=w.ends_at)))
        ORDER BY w.id DESC LIMIT {take}").select_as::<Value>().await?;
    let next = if data.len() > q.limit as usize {
        data.truncate(q.limit as usize);
        data.last().and_then(|v| v["id"].as_i64())
    } else {
        None
    };
    Ok(Json(
        json!({"basis":"current_canonical_windows","period":period,"data":data,"next_before":next}),
    ))
}
