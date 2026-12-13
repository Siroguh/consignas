use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde_json::Value;

pub async fn replay(key: Uuid, payload: &Value) -> laravel::Result<Option<Value>> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended({key}::text, 94317))")
        .statement()
        .await?;
    let stored = db::query!("SELECT payload, receipt FROM production_commands WHERE command_id = {key}")
        .select_one_as::<Stored>()
        .await?;
    match stored {
        Some(stored) if super::same_command(&stored.payload, payload) => Ok(Some(stored.receipt)),
        Some(_) => Err(laravel::abort(409)),
        None => Ok(None),
    }
}

pub async fn begin(key: Uuid, actor: i64, kind: &str, on: Date, reason: &str, payload: &Value) -> laravel::Result<i64> {
    if reason.trim().is_empty() || reason.len() > 4096 {
        invalid!(reason => "A reason is required.");
    }
    let now = laravel::now();
    db::query!(
        "INSERT INTO production_commands(command_id, actor_id, kind, occurred_on, recorded_at, reason, payload)
        VALUES ({key}, {actor}, {kind}, {on}, {now}, {reason}, {payload}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .or_abort(500)
}

pub async fn seal(id: i64, receipt: Value) -> laravel::Result<Value> {
    let now = laravel::now();
    db::query!("UPDATE production_commands SET receipt = {receipt}, sealed_at = {now} WHERE id = {id}")
        .update()
        .await?;
    Ok(receipt)
}

pub fn today() -> laravel::Result<Date> {
    Ok(laravel::now().in_tz(super::plan_stages::TIMEZONE)?.date())
}

pub fn decimal(value: &str, field: &str) -> laravel::Result<Decimal> {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let mut parts = unsigned.split('.');
    let integer = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if value.len() > 80
        || integer.is_empty()
        || !integer.bytes().all(|b| b.is_ascii_digit())
        || fraction.is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
        || parts.next().is_some()
    {
        invalid!(field.to_owned() => "Use an exact decimal string without exponent notation (at most 80 characters).");
    }
    value.parse().map_err(|_| laravel::abort(422))
}

#[derive(db::FromRow)]
struct Stored {
    #[db(json)]
    payload: Value,
    #[db(json)]
    receipt: Value,
}
