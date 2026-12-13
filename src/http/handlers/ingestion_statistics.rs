use crate::{actions::native_statistics, http::guards::IngestionSource};
use laravel::prelude::*;
use serde_json::Value;

pub async fn store(
    Authenticated(source): Authenticated<IngestionSource>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    native_statistics::receive(source.id, super::capture_events::payload(&request)?)
        .await
        .map(Json)
}
