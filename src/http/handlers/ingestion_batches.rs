use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde_json::Value;

use crate::actions::ingestion;
use crate::http::guards::IngestionSource;

#[laravel::input]
#[validate(anyone)]
#[serde(deny_unknown_fields)]
pub struct StoreBatch {
    #[validate(required, one_of("1"))]
    pub protocol_version: String,
    #[validate(required, max_length(255))]
    pub batch_key: String,
    #[validate(required, max_length(255))]
    pub epoch_key: String,
    #[validate(required, one_of("live", "history"))]
    pub lane: String,
    #[validate(required, min_items(1), max_items(500))]
    pub items: Vec<Value>,
}

pub async fn store(
    Authenticated(source): Authenticated<IngestionSource>,
    input: ValidRequest<StoreBatch>,
) -> laravel::Result<Response> {
    let request = input.request();
    if !request.header("content-type").is_some_and(|content_type| {
        content_type
            .split(';')
            .next()
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(laravel::abort(415));
    }
    let payload = request.content().or_abort(400)?;
    let receipt = ingestion::receive(source.id, payload).await?;
    Ok(Json(receipt.body).with_status(if receipt.conflict { 409 } else { 200 }))
}
