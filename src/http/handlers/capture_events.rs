use crate::{actions::capture_events, http::guards::IngestionSource};
use laravel::prelude::*;

pub async fn store(
    Authenticated(source): Authenticated<IngestionSource>,
    request: Request,
) -> laravel::Result<Json<serde_json::Value>> {
    let receipt = capture_events::event(source.id, payload(&request)?).await?;
    Ok(Json(receipt))
}

pub(super) fn payload(request: &Request) -> laravel::Result<&[u8]> {
    if !request.header("content-type").is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(laravel::abort(415));
    }
    Ok(request.content().or_abort(400)?.as_ref())
}
