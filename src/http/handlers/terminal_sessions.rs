use laravel::http::NoContent;
use laravel::prelude::*;

use crate::http::terminal_access;

pub async fn store(request: Request) -> laravel::Result<Response> {
    let (id, expires) = terminal_access::authorize(&request).await?;
    let response = NoContent.with_header("cache-control", "no-store");
    if request.header("x-terminal-upgrade") != Some("websocket") {
        return Ok(response.with_header("x-terminal-session", "page"));
    }
    let handle = terminal_access::issue(id, expires).await?;
    Ok(response.with_header("x-terminal-session", handle))
}

pub async fn destroy(request: Request) -> laravel::Result<NoContent> {
    let handle = request
        .bearer_token()
        .and_then(|token| token.strip_prefix("tty."))
        .or_abort(403)?;
    terminal_access::close(handle).await?;
    Ok(NoContent)
}
