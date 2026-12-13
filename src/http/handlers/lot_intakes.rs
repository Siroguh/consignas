use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::lot_intakes;
use crate::models::{ApiToken, Lot, ProductionPolicy};

pub async fn show(Authenticated(token): Authenticated<ApiToken>, lot: Lot) -> laravel::Result<Json<Value>> {
    token.authorize(ProductionPolicy::read, ()).await?;
    Ok(super::record(json!({"data":lot_intakes::snapshot(lot.id).await?})))
}
