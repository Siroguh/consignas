use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::{Validate, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::observation_numeric;

#[derive(Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct Interpretation {
    pub value_status: String,
    pub numeric_value: Option<String>,
    pub unit: Option<String>,
    pub observed_at: Option<Timestamp>,
    pub parse_error: Option<String>,
    pub quality: String,
    pub excluded: bool,
}

#[derive(Serialize)]
pub struct Correction {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
    pub interpretation: Interpretation,
}

pub async fn publish(variant: i64, actor: i64, input: &Correction) -> laravel::Result<Value> {
    let value = &input.interpretation;
    let numeric: Option<Decimal> = match value
        .numeric_value
        .as_deref()
        .map(observation_numeric::parse)
        .transpose()
    {
        Ok(numeric) => numeric,
        Err(error) => invalid!("interpretation.numeric_value" => error),
    };
    if !(1..i32::MAX).contains(&input.expected_revision)
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || input.reason.contains('\0')
        || !matches!(
            value.value_status.as_str(),
            "numeric" | "unknown" | "unavailable" | "invalid"
        )
        || (value.value_status == "numeric") != numeric.is_some()
        || (value.value_status == "invalid") != value.parse_error.is_some()
        || value
            .parse_error
            .as_ref()
            .is_some_and(|s| s.trim().is_empty() || s.len() > 4096 || s.contains('\0'))
        || value.unit.as_ref().is_some_and(|s| s.len() > 255 || s.contains('\0'))
        || !matches!(value.quality.as_str(), "recorded" | "disputed")
        || value.observed_at.is_some_and(|at| at.as_nanosecond() % 1000 != 0)
    {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id":actor,"variant_id":variant,"input":input});
    let key = input.command_id.to_string();
    db::transaction(async |_| {
        db::query!("SELECT s.id FROM sources s JOIN reading_variants v ON v.source_id=s.id WHERE v.id={variant} FOR SHARE OF s")
            .scalar::<i64>().await?.or_abort(404)?;
        let source = db::query!("SELECT source_id,reading_id FROM reading_variants WHERE id = {variant} FOR NO KEY UPDATE")
            .select_one_as::<Variant>().await?.or_abort(404)?;
        if let Some(stored) = db::query!("SELECT id,command_payload FROM observation_versions WHERE variant_id = {variant} AND change_key = {key}")
            .select_one_as::<Stored>().await? {
            if stored.command_payload != payload { return Err(laravel::abort(409)); }
            return show(stored.id).await;
        }
        let previous = db::query!("SELECT id,revision FROM observation_versions WHERE variant_id = {variant} ORDER BY revision DESC LIMIT 1")
            .select_one_as::<Previous>().await?.or_abort(409)?;
        if super::reading_windows::mode(source.source_id).await?.is_some() { return Err(laravel::abort(409)); }
        if previous.revision != input.expected_revision { return Err(laravel::abort(409)); }
        let revision = previous.revision + 1;
        let now = laravel::now();
        let id = db::query!("INSERT INTO observation_versions(source_id,reading_id,variant_id,revision,previous_id,change_key,actor_id,recorded_at,
            reason,normalizer_version,value_status,numeric_value,unit,observed_at,parse_error,quality,excluded,command_payload)
            VALUES ({source.source_id},{source.reading_id},{variant},{revision},{previous.id},{key},{actor},{now},
                {input.reason},'operator-correction-v1',{value.value_status},{numeric},{value.unit},{value.observed_at},
                {value.parse_error},{value.quality},{value.excluded},{payload}) RETURNING id")
            .insert_returning_id().await?.or_abort(500)?;
        show(id).await
    }).await
}

pub async fn show(id: i64) -> laravel::Result<Value> {
    db::query!(
        "SELECT (to_jsonb(o)-'command_payload') || jsonb_build_object('numeric_value',o.numeric_value::text)
        FROM observation_versions o WHERE id = {id}"
    )
    .scalar::<Value>()
    .await?
    .or_abort(404)
}

pub async fn history(variant: i64, before: Option<i32>, limit: u32) -> laravel::Result<Value> {
    db::query!("SELECT id FROM reading_variants WHERE id = {variant}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let take = i64::from(limit) + 1;
    let mut rows = db::query!(
        "SELECT (to_jsonb(o)-'command_payload') || jsonb_build_object('numeric_value',o.numeric_value::text)
        FROM observation_versions o WHERE variant_id = {variant} AND ({before}::integer IS NULL OR revision < {before})
        ORDER BY revision DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more
        .then(|| rows.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(json!({"data":rows,"next_before":next}))
}

#[derive(db::FromRow)]
struct Variant {
    source_id: i64,
    reading_id: i64,
}
#[derive(db::FromRow)]
struct Previous {
    id: i64,
    revision: i32,
}
#[derive(db::FromRow)]
struct Stored {
    id: i64,
    #[db(json)]
    command_payload: Value,
}
