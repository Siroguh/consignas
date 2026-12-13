use crate::models::{ApiToken, ProductionPolicy};
use laravel::prelude::*;
use serde_json::{Value, json};

pub async fn show(Authenticated(token): Authenticated<ApiToken>) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    Ok(Json(json!({
        "actor_id": token.actor_id,
        "can_write_production": token.can_write_production,
        "can_write_plans": token.can_write_plans,
        "can_write_catalogue": token.can_write_catalogue,
    })))
}
