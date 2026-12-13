use crate::actions::incidents::{self, Note};
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::Value;

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreIncident {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    pub lot_id: i64,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, max_length(10000))]
    pub description: String,
    pub occurred_on: Option<Date>,
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct EditIncident {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    expected_revision: i32,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(required, max_length(10000))]
    pub description: String,
    pub occurred_on: Option<Date>,
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    chamber_id: Option<i64>,
    #[validate(one_of("recorded", "active", "ended", "unknown", "superseded"))]
    fact_status: Option<String>,
    #[validate(one_of("open", "following", "closed"))]
    status: Option<String>,
    new_evidence_since_closure: Option<bool>,
    #[validate(min_value(1))]
    pub lot_id: Option<i64>,
    #[validate(min_value(1))]
    pub before: Option<i64>,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    pub limit: u32,
}

#[laravel::input]
#[validate(authorize(ProductionPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct DeleteIncident {
    command_id: laravel::str::Uuid,
    #[validate(min_value(1))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn destroy(
    _: Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Valid(input): Valid<DeleteIncident>,
) -> laravel::Result<Json<Value>> {
    incidents::delete(
        id,
        super::UNATTRIBUTED,
        input.command_id,
        input.expected_revision,
        &input.reason,
    )
    .await
    .map(super::record)
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    let criteria = incidents::Criteria {
        chamber: filters.chamber_id,
        lot: filters.lot_id,
        fact_status: filters.fact_status,
        status: filters.status,
        new_evidence: filters.new_evidence_since_closure,
    };
    incidents::list(criteria, filters.before, filters.limit).await.map(Json)
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(id): Params<i64>,
) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    incidents::show(id).await.map(Json)
}

pub async fn store(_: Authenticated<ApiToken>, Valid(input): Valid<StoreIncident>) -> laravel::Result<Json<Value>> {
    incidents::create(
        input.lot_id,
        super::UNATTRIBUTED,
        input.command_id,
        &Note {
            title: input.title,
            description: input.description,
            occurred_on: input.occurred_on,
        },
    )
    .await
    .map(super::record)
}

pub async fn update(
    _: Authenticated<ApiToken>,
    Params(id): Params<i64>,
    Valid(input): Valid<EditIncident>,
) -> laravel::Result<Json<Value>> {
    incidents::edit(
        id,
        super::UNATTRIBUTED,
        input.command_id,
        input.expected_revision,
        &Note {
            title: input.title,
            description: input.description,
            occurred_on: input.occurred_on,
        },
    )
    .await
    .map(super::record)
}
