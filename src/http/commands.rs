use laravel::prelude::*;
use laravel::str::{self, Uuid};

pub fn key(request: &Request, body: Option<Uuid>) -> laravel::Result<Uuid> {
    let header = request
        .header("Idempotency-Key")
        .map(|value| value.parse::<Uuid>().map_err(|_| laravel::abort(400)))
        .transpose()?;
    if header.is_some() && body.is_some() && header != body {
        return Err(laravel::abort(400));
    }
    Ok(header.or(body).unwrap_or_else(str::uuid))
}

pub fn revision(request: &Request) -> laravel::Result<Option<i32>> {
    request
        .header("If-Match")
        .map(|value| {
            value
                .trim_matches('"')
                .parse::<i32>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| laravel::abort(400))
        })
        .transpose()
}
