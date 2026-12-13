use crate::actions::lot_quantities::{self, Correction};
use crate::models::ApiToken;
use laravel::prelude::*;
use serde_json::Value;

pub async fn update(
    _: Authenticated<ApiToken>,
    Params(lot): Params<i64>,
    Valid(input): Valid<Correction>,
) -> laravel::Result<Json<Value>> {
    lot_quantities::correct(lot, super::UNATTRIBUTED, input)
        .await
        .map(super::record)
}
