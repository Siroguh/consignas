use crate::models::{ApiToken, CataloguePolicy, PlanPolicy, ProductionPolicy};
use laravel::auth::Authenticatable;
use laravel::prelude::*;
use serde_json::{Value, json};

pub async fn show(Authenticated(token): Authenticated<ApiToken>) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    Ok(Json(json!({
        "workspace": token.auth_id(),
        "can_write_production": token.can(ProductionPolicy::write, ()).await?,
        "can_write_plans": token.can(PlanPolicy::write, ()).await?,
        "can_write_catalogue": token.can(CataloguePolicy::write, ()).await?,
    })))
}
