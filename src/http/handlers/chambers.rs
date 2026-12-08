use laravel::pagination::Paginator;
use laravel::prelude::*;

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
