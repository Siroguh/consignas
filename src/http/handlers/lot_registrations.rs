use crate::{
    actions::lot_registrations::{self, Document, Save},
    models::{ApiToken, ProductionPolicy},
};
use laravel::{db, prelude::*, str::Uuid};
use serde_json::{Value, json};

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Store {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
    document: Document,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Valid(input): Valid<Store>,
) -> laravel::Result<Json<Value>> {
    lot_registrations::save(
        None,
        token.actor_id,
        &Save {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            reason: input.reason,
            document: input.document,
        },
    )
    .await
    .map(Json)
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Valid(input): Valid<Store>,
) -> laravel::Result<Json<Value>> {
    lot_registrations::save(
        Some(id),
        token.actor_id,
        &Save {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            reason: input.reason,
            document: input.document,
        },
    )
    .await
    .map(Json)
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    pub(super) before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    pub(super) limit: u32,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let take = i64::from(filters.limit) + 1;
    let mut rows=db::query!("SELECT jsonb_build_object('registration_id',r.id,'code',v.content->'code','revision',v.revision,
        'quantity',v.content->'quantity','pending',v.content->'pending','lot_id',p.lot_id,'status',CASE WHEN p.lot_id IS NULL THEN 'pending' ELSE 'published' END)
        FROM lot_registrations r JOIN LATERAL(SELECT * FROM lot_registration_revisions WHERE registration_id=r.id ORDER BY revision DESC LIMIT 1) v ON true
        LEFT JOIN lot_registration_publications p ON p.registration_id=r.id WHERE ({filters.before}::bigint IS NULL OR r.id<{filters.before})
        ORDER BY r.id DESC LIMIT {take}").select_as::<Value>().await?;
    let more = rows.len() > filters.limit as usize;
    rows.truncate(filters.limit as usize);
    let next = more
        .then(|| rows.last().and_then(|row| row["registration_id"].as_i64()))
        .flatten();
    Ok(Json(json!({"data":rows,"next_before":next})))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    lot_registrations::show(id).await.map(Json)
}
