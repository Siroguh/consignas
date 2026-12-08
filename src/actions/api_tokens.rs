use laravel::db;
use laravel::prelude::*;
use laravel::str;
use sha2::{Digest, Sha256};

pub async fn issue(
    actor: i64,
    name: &str,
    write: bool,
    plans: bool,
    production: bool,
    days: u32,
) -> laravel::Result<(i64, String)> {
    if name.trim().is_empty() || name.len() > 255 || !(1..=365).contains(&days) {
        return Err(laravel::abort(422));
    }
    db::query!("SELECT id FROM actors WHERE id = {actor}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let token = str::random(64);
    let digest = hex::encode(Sha256::digest(&token));
    let now = laravel::now();
    let expiry = now.plus(i64::from(days).days());
    let id = db::query!(
        "INSERT INTO api_tokens(actor_id, name, token_sha256, can_write_catalogue, can_write_plans, can_write_production, created_at, expires_at)
         VALUES ({actor}, {name}, {digest}, {write}, {plans}, {production}, {now}, {expiry}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .or_abort(500)?;
    Ok((id, token))
}

pub async fn revoke(id: i64) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!("UPDATE api_tokens SET revoked_at = COALESCE(revoked_at, {now}) WHERE id = {id}")
        .update()
        .await?;
    Ok(())
}
