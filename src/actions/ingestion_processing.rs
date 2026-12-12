use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use super::observation_numeric;

const NORMALIZER: &str = "ha-state-decimal-v2";

#[derive(Debug, db::FromRow)]
pub struct Claim {
    pub batch_id: i64,
    pub lease_token: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Blocked,
    LostLease,
}

#[derive(Debug, thiserror::Error)]
#[error("The processing lease expired before publication")]
struct ExpiredLease;

pub async fn claim(lane: &str) -> laravel::Result<Option<Claim>> {
    if !matches!(lane, "live" | "history") {
        return Err(laravel::abort(422));
    }
    let now = laravel::now();
    let until = now.plus(1.minute());
    db::query!(
        "WITH candidate AS (
            SELECT w.batch_id FROM ingestion_work w JOIN ingestion_batches b ON b.id = w.batch_id
             WHERE b.sealed_at IS NOT NULL AND b.lane = {lane}
             AND NOT EXISTS(SELECT 1 FROM source_reading_storage WHERE source_id=b.source_id) AND (
                (w.state IN ('pending', 'retry') AND w.available_at <= {now})
                OR (w.state = 'running' AND w.leased_until <= {now}))
            ORDER BY w.available_at, w.batch_id FOR UPDATE OF w SKIP LOCKED LIMIT 1
        )
        UPDATE ingestion_work w SET state = 'running', attempts = attempts + 1,
            lease_token = lease_token + 1, leased_until = {until}, last_error = NULL
        FROM candidate c WHERE w.batch_id = c.batch_id
        RETURNING w.batch_id, w.lease_token"
    )
    .update_returning_as()
    .await
}

pub async fn process(claim: &Claim) -> laravel::Result<Outcome> {
    let variants = db::query!(
        "SELECT DISTINCT v.id, v.source_id, v.reading_id, v.raw_state, v.raw_unit, v.observed_at
         FROM ingestion_batch_items i JOIN reading_variants v ON v.id = i.variant_id
         WHERE i.batch_id = {claim.batch_id} ORDER BY v.id"
    )
    .select_as::<Variant>()
    .await?;
    let interpretations = serde_json::to_value(variants.into_iter().map(interpret).collect::<Vec<_>>())?;

    let result = db::transaction(async |_| {
        let now = laravel::now();
        let owner = db::query!(
            "SELECT batch_id FROM ingestion_work WHERE batch_id = {claim.batch_id}
             AND lease_token = {claim.lease_token} AND state = 'running' AND leased_until > {now}
             FOR UPDATE"
        )
        .scalar::<i64>()
        .await?;
        if owner.is_none() {
            return Ok(Outcome::LostLease);
        }
        let source = db::query!(
            "SELECT s.id FROM sources s JOIN ingestion_batches b ON b.source_id=s.id
            WHERE b.id={claim.batch_id} FOR SHARE OF s"
        )
        .scalar::<i64>()
        .await?
        .or_abort(500)?;
        if super::reading_windows::mode(source).await?.is_some() {
            return Ok(Outcome::LostLease);
        }
        let actor = db::query!(
            "SELECT id FROM actors WHERE kind = 'system' AND label = 'Ingestion interpretation'
             ORDER BY id LIMIT 1"
        )
        .scalar::<i64>()
        .await?
        .or_abort(500)?;

        db::query!(
            "INSERT INTO observation_versions
                (source_id, reading_id, variant_id, revision, change_key, actor_id, recorded_at,
                 reason, normalizer_version, value_status, numeric_value, unit, observed_at, parse_error)
             SELECT i.source_id, i.reading_id, i.variant_id, 1, 'initial-interpretation', {actor}, {now},
                'Initial interpretation of retained evidence', {NORMALIZER}, i.value_status,
                i.numeric_value, i.unit, i.observed_at, i.parse_error
             FROM jsonb_to_recordset({interpretations}::jsonb) AS i(
                source_id bigint, reading_id bigint, variant_id bigint, value_status text,
                numeric_value numeric, unit text, observed_at timestamptz, parse_error text)
             ORDER BY i.variant_id
             ON CONFLICT (variant_id, revision) DO NOTHING"
        )
        .insert()
        .await?;

        let quarantined = db::query!(
            "SELECT EXISTS (SELECT 1 FROM ingestion_batch_items
             WHERE batch_id = {claim.batch_id} AND disposition = 'quarantined')"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        let state = if quarantined { "blocked" } else { "completed" };
        let error = quarantined.then_some("quarantined_items_require_review");
        let published_at = laravel::now();
        let completed_at: Option<Timestamp> = (!quarantined).then(|| published_at.clone().into());
        let changed = db::query!(
            "UPDATE ingestion_work SET state = {state}, leased_until = NULL,
                completed_at = {completed_at}, last_error = {error}
             WHERE batch_id = {claim.batch_id} AND lease_token = {claim.lease_token}
                AND state = 'running' AND leased_until > {published_at}"
        )
        .update()
        .await?;
        if changed != 1 {
            return Err(ExpiredLease.into());
        }
        Ok(if quarantined {
            Outcome::Blocked
        } else {
            Outcome::Completed
        })
    })
    .await;
    match result {
        Err(error) if error.is::<ExpiredLease>() => Ok(Outcome::LostLease),
        result => result,
    }
}

pub async fn retry(claim: &Claim) -> laravel::Result<bool> {
    let available = laravel::now().plus(1.minute());
    let changed = db::query!(
        "UPDATE ingestion_work SET state = 'retry', available_at = {available}, leased_until = NULL,
            last_error = 'interpretation_failed'
         WHERE batch_id = {claim.batch_id} AND lease_token = {claim.lease_token} AND state = 'running'"
    )
    .update()
    .await?;
    Ok(changed == 1)
}

pub async fn run(limit: u32) -> laravel::Result<u32> {
    let mut processed = 0;
    for turn in 0..limit {
        let (preferred, fallback) = if turn % 4 == 3 {
            ("history", "live")
        } else {
            ("live", "history")
        };
        let next = match claim(preferred).await? {
            Some(claim) => Some(claim),
            None => claim(fallback).await?,
        };
        let Some(claim) = next else { break };
        match process(&claim).await {
            Ok(Outcome::Completed | Outcome::Blocked) => processed += 1,
            Ok(Outcome::LostLease) => (),
            Err(error) => {
                tracing::error!(batch_id = claim.batch_id, %error, "Ingestion interpretation failed");
                retry(&claim).await?;
            }
        }
    }
    Ok(processed)
}

#[derive(db::FromRow)]
struct Variant {
    id: i64,
    source_id: i64,
    reading_id: i64,
    raw_state: String,
    raw_unit: Option<String>,
    observed_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct Interpretation {
    source_id: i64,
    reading_id: i64,
    variant_id: i64,
    value_status: &'static str,
    numeric_value: Option<Decimal>,
    unit: Option<String>,
    observed_at: Option<Timestamp>,
    parse_error: Option<String>,
}

fn interpret(variant: Variant) -> Interpretation {
    let (value_status, numeric_value, parse_error) = match variant.raw_state.trim() {
        "unknown" => ("unknown", None, None),
        "unavailable" => ("unavailable", None, None),
        text => match observation_numeric::parse(text) {
            Ok(value) => ("numeric", Some(value), None),
            Err(error) => ("invalid", None, Some(error)),
        },
    };
    Interpretation {
        source_id: variant.source_id,
        reading_id: variant.reading_id,
        variant_id: variant.id,
        value_status,
        numeric_value,
        unit: variant.raw_unit,
        observed_at: variant.observed_at,
        parse_error,
    }
}
