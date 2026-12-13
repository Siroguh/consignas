use super::lot_registrations::Filters;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::{db, prelude::*};
use serde_json::{Value, json};

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    db::query!("SELECT id FROM lot_registrations WHERE id={id}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let take = i64::from(filters.limit) + 1;
    let mut rows = db::query!(
        "SELECT to_jsonb(r) FROM lot_registration_revisions r WHERE registration_id={id}
        AND ({filters.before}::bigint IS NULL OR revision<{filters.before}) ORDER BY revision DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = rows.len() > filters.limit as usize;
    rows.truncate(filters.limit as usize);
    let next = more
        .then(|| rows.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(super::record(json!({"data":rows,"next_before":next})))
}
