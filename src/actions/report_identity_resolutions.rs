use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
pub struct Resolution {
    pub command_id: Uuid,
    pub left_reading_id: i64,
    pub right_reading_id: i64,
    pub expected_revision: i32,
    pub expected_left_variant_count: i64,
    pub expected_right_variant_count: i64,
    pub decision: String,
    pub canonical_reading_id: Option<i64>,
    pub reason: String,
    pub evidence: String,
}

pub async fn publish(sensor: i64, actor: i64, input: &Resolution) -> laravel::Result<Value> {
    let (left, right) = (input.left_reading_id, input.right_reading_id);
    if left < 1
        || left >= right
        || !(0..i32::MAX).contains(&input.expected_revision)
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || input.reason.contains('\0')
        || input.evidence.trim().is_empty()
        || input.evidence.len() > 16384
        || input.evidence.contains('\0')
        || !matches!(input.decision.as_str(), "equivalent" | "revoked")
        || (input.decision == "equivalent") != input.canonical_reading_id.is_some()
        || input.canonical_reading_id.is_some_and(|id| id != left && id != right)
    {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id":actor,"sensor_id":sensor,"input":input});
    db::transaction(async |_| {
        let source=db::query!("SELECT s.id FROM sources s JOIN sensors t ON t.source_id = s.id WHERE t.id = {sensor} FOR UPDATE OF s")
            .scalar::<i64>().await?.or_abort(404)?;
        if let Some(stored) = db::query!("SELECT id,command_payload FROM report_identity_resolutions WHERE sensor_id = {sensor} AND command_id = {input.command_id}")
            .select_one_as::<Stored>().await? {
            if stored.command_payload != payload { return Err(laravel::abort(409)); }
            return show(stored.id).await;
        }
        let pair = db::query!("SELECT count(*) FROM readings WHERE sensor_id = {sensor} AND id IN ({left},{right})").scalar::<i64>().await?;
        if super::reading_windows::mode(source).await?.is_some() { return Err(laravel::abort(409)); }
        if pair != Some(2) { return Err(laravel::abort(422)); }
        let previous = db::query!("SELECT id,revision FROM current_report_identity_resolutions WHERE left_reading_id = {left} AND right_reading_id = {right}")
            .select_one_as::<Previous>().await?;
        if previous.as_ref().map_or(0,|p| p.revision) != input.expected_revision { return Err(laravel::abort(409)); }
        if previous.is_none() && input.decision == "revoked" { return Err(laravel::abort(422)); }
        let left_count = db::query!("SELECT count(*) FROM reading_variants WHERE reading_id = {left}").scalar::<i64>().await?.or_abort(500)?;
        let right_count = db::query!("SELECT count(*) FROM reading_variants WHERE reading_id = {right}").scalar::<i64>().await?.or_abort(500)?;
        if left_count != input.expected_left_variant_count || right_count != input.expected_right_variant_count { return Err(laravel::abort(409)); }
        let valid = db::query!("SELECT valid_report_identity_link({sensor},{left},{right},{input.canonical_reading_id})").scalar::<bool>().await?;
        if valid != Some(true) { return Err(laravel::abort(422)); }
        let previous_id = previous.map(|p| p.id);
        let revision = input.expected_revision + 1;
        let now = laravel::now();
        let id = db::query!("INSERT INTO report_identity_resolutions(sensor_id,left_reading_id,right_reading_id,revision,previous_id,
            command_id,command_payload,actor_id,recorded_at,reason,evidence,decision,canonical_reading_id,left_variant_count,right_variant_count)
            VALUES ({sensor},{left},{right},{revision},{previous_id},{input.command_id},{payload},{actor},{now},{input.reason},{input.evidence},
                {input.decision},{input.canonical_reading_id},{left_count},{right_count}) RETURNING id").insert_returning_id().await?.or_abort(500)?;
        show(id).await
    }).await
}

pub async fn show(id: i64) -> laravel::Result<Value> {
    db::query!("SELECT to_jsonb(r)-'command_payload' FROM report_identity_resolutions r WHERE id = {id}")
        .scalar::<Value>()
        .await?
        .or_abort(404)
}

pub async fn history(sensor: i64, reading: Option<i64>, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    let take = i64::from(limit) + 1;
    let mut rows = db::query!("SELECT (to_jsonb(r)-'command_payload') || jsonb_build_object('is_current',e.id IS NOT NULL,'applicable',COALESCE(e.applicable,false))
        FROM report_identity_resolutions r LEFT JOIN effective_report_identity_resolutions e ON e.id = r.id
        WHERE r.sensor_id = {sensor} AND ({reading}::bigint IS NULL OR {reading} IN (r.left_reading_id,r.right_reading_id))
            AND ({before}::bigint IS NULL OR r.id < {before}) ORDER BY r.id DESC LIMIT {take}").select_as::<Value>().await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more.then(|| rows.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(json!({"data":rows,"next_before":next}))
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
