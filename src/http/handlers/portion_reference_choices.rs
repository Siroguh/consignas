use crate::actions::production;
use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    Params(portion): Params<i64>,
) -> laravel::Result<Json<Vec<i64>>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    production::departure_choices(portion).await.map(Json)
}
