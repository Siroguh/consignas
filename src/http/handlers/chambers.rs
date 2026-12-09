use laravel::pagination::Paginator;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

use crate::actions::chambers::{self as catalogue, Registration, Rename};
use crate::models::{ApiToken, CataloguePolicy, Chamber};

#[laravel::query]
pub struct Filters {
    #[default]
    include_archived: bool,
    #[default = 50]
    #[validate(min_value(1), max_value(100))]
    per_page: u64,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Json<Paginator<Chamber>>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let mut chambers = Chamber::query().order_by(Chamber::code.asc());
    if !filters.include_archived {
        chambers = chambers.filter(Chamber::archived_at.is_null());
    }
    Ok(Json(chambers.paginate(filters.per_page).await?))
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, chamber: Chamber) -> laravel::Result<Json<Chamber>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    Ok(Json(chamber))
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct StoreChamber {
    command_id: Uuid,
    #[validate(required, max_length(255))]
    code: String,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, one_of("chamber", "storage"))]
    kind: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    Valid(input): Valid<StoreChamber>,
) -> laravel::Result<Json<Value>> {
    catalogue::register(
        token.actor_id,
        &Registration {
            command_id: input.command_id,
            code: input.code,
            name: input.name,
            kind: input.kind,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct RenameChamber {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(4096))]
    reason: String,
}

pub async fn update(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<RenameChamber>,
) -> laravel::Result<Json<Value>> {
    catalogue::rename(
        chamber.id,
        token.actor_id,
        &Rename {
            command_id: input.command_id,
            expected_revision: input.expected_revision,
            name: input.name,
            reason: input.reason,
        },
    )
    .await
    .map(Json)
}
