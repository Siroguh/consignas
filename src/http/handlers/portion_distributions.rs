use crate::actions::portion_distributions::{self, Distribution};
use crate::models::ApiToken;
use laravel::prelude::*;
use serde_json::Value;

pub async fn store(
    _: Authenticated<ApiToken>,
    Params(portion): Params<i64>,
    Valid(input): Valid<Distribution>,
) -> laravel::Result<Json<Value>> {
    portion_distributions::distribute(portion, super::UNATTRIBUTED, input)
        .await
        .map(super::record)
}
