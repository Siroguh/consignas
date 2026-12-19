use crate::{
    actions::alert_rules,
    models::{ApiToken, PlanPolicy},
};
use laravel::prelude::*;
use serde_json::Value;

pub async fn index(Authenticated(token): Authenticated<ApiToken>) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    Ok(Json(alert_rules::catalogue()))
}
