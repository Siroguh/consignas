use crate::actions::chamber_control;
use crate::models::{ApiToken, Chamber, ProductionPolicy};
use laravel::prelude::*;
use serde_json::Value;

pub async fn show(Authenticated(token): Authenticated<ApiToken>, chamber: Chamber) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    chamber_control::current(chamber.id).await.map(Json)
}
