use crate::{actions::reading_windows, http::guards::IngestionSource};
use laravel::prelude::*;
use serde_json::Value;

pub async fn store(
    Authenticated(source): Authenticated<IngestionSource>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    Ok(Json(
        reading_windows::receive(source.id, super::capture_events::payload(&request)?).await?,
    ))
}
