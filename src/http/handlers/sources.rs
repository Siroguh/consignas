use laravel::pagination::Paginator;
use laravel::prelude::*;

use crate::models::{ApiToken, CataloguePolicy, Source};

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
) -> laravel::Result<Json<Paginator<Source>>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let mut sources = Source::query().order_by(Source::id.asc());
    if !filters.include_archived {
        sources = sources.filter(Source::archived_at.is_null());
    }
    Ok(Json(sources.paginate(filters.per_page).await?))
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, source: Source) -> laravel::Result<Json<Source>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    Ok(Json(source))
}
