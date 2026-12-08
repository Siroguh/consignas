use crate::{actions::recovery, http::guards::IngestionSource};
use laravel::prelude::*;

pub async fn store(
    Authenticated(source): Authenticated<IngestionSource>,
    request: Request,
) -> laravel::Result<Response> {
    let receipt = recovery::page(source.id, super::capture_events::payload(&request)?).await?;
    Ok(Json(receipt.body).with_status(if receipt.conflict { 409 } else { 200 }))
}
