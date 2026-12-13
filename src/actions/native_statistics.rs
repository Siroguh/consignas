use laravel::{db, prelude::*, time::Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const POLICY: &str = "ha-five-minute-time-weighted-v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    protocol_version: String,
    epoch_key: String,
    entity_key: String,
    unit: String,
    generated_at: Timestamp,
    windows: Vec<Statistic>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Statistic {
    starts_at: Timestamp,
    mean: f64,
    minimum: Option<f64>,
    maximum: Option<f64>,
}

pub async fn receive(source: i64, payload: &[u8]) -> laravel::Result<Value> {
    let batch: Batch = serde_json::from_slice(payload).map_err(|_| laravel::abort(422))?;
    if batch.protocol_version != POLICY
        || batch.windows.is_empty()
        || batch.windows.len() > 2016
        || batch.generated_at > laravel::now().timestamp()
        || batch.generated_at.as_nanosecond() % 1000 != 0
        || batch.entity_key.len() > 255
        || batch.epoch_key.len() > 255
    {
        return Err(laravel::abort(422));
    }
    let mut previous = None;
    for window in &batch.windows {
        if window.starts_at.as_nanosecond().rem_euclid(300_000_000_000) != 0
            || window.starts_at.checked_add(5.minutes())? > batch.generated_at
            || previous.is_some_and(|p| p >= window.starts_at)
            || window.minimum.zip(window.maximum).is_some_and(|(min, max)| min > max)
            || window.minimum.is_some_and(|min| window.mean < min - 1e-8)
            || window.maximum.is_some_and(|max| window.mean > max + 1e-8)
        {
            return Err(laravel::abort(422));
        }
        previous = Some(window.starts_at);
    }
    let windows = serde_json::to_value(&batch.windows)?;
    let hash = Sha256::digest(payload).to_vec();
    db::transaction_with_attempts(3, async |_| {
        db::query!("SELECT id FROM sources WHERE id={source} AND archived_at IS NULL FOR UPDATE")
            .scalar::<i64>().await?.or_abort(401)?;
        let epoch=db::query!("SELECT id FROM source_epochs WHERE source_id={source} AND epoch_key={batch.epoch_key}")
            .scalar::<i64>().await?.or_abort(422)?;
        let sensor=db::query!("SELECT id FROM sensors WHERE source_id={source} AND entity_key={batch.entity_key}
            AND CASE metric WHEN 'temperature' THEN '°C' ELSE '%' END={batch.unit}")
            .scalar::<i64>().await?.or_abort(422)?;
        let inserted = db::query!("INSERT INTO sensor_native_statistics(sensor_id,starts_at,source_epoch_id,mean,minimum,maximum,unit,generated_at,payload_sha256)
            SELECT {sensor},n.starts_at,{epoch},n.mean,n.minimum,n.maximum,{batch.unit},{batch.generated_at},{hash}
            FROM jsonb_to_recordset({windows}::jsonb) n(starts_at timestamptz,mean numeric,minimum numeric,maximum numeric)
            WHERE NOT EXISTS(SELECT 1 FROM sensor_reading_windows w WHERE w.sensor_id={sensor} AND w.starts_at=n.starts_at)
            ON CONFLICT(sensor_id,starts_at) DO NOTHING").insert().await?;
        Ok(json!({"protocol_version":POLICY,"source_id":source,"epoch_key":batch.epoch_key,
            "entity_key":batch.entity_key,"window_count":batch.windows.len(),"inserted":inserted.rows_affected(),
            "payload_sha256":hex::encode(&hash),"processed":true}))
    }).await
}
