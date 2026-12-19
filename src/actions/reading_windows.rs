use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SECONDS: i64 = 300;
pub const POLICY: &str = "five-minute-sample-mean-v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub entity_key: String,
    pub starts_at: Timestamp,
    pub sample_count: i64,
    pub numeric_count: i64,
    pub value_sum: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub first_observed_at: Timestamp,
    pub last_observed_at: Timestamp,
    pub unit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub protocol_version: String,
    pub epoch_key: String,
    pub lane: String,
    pub generated_at: Timestamp,
    pub windows: Vec<Window>,
}

pub async fn receive(source: i64, payload: &[u8]) -> laravel::Result<Value> {
    if payload.len() > 1024 * 1024 {
        return Err(laravel::abort(413));
    }
    let delivery: Delivery = serde_json::from_slice(payload).map_err(|_| laravel::abort(422))?;
    let now = laravel::now().timestamp();
    if delivery.protocol_version != POLICY
        || !matches!(delivery.lane.as_str(), "live" | "history")
        || delivery.windows.is_empty()
        || delivery.windows.len() > 500
        || delivery.generated_at > now
        || delivery.generated_at.as_nanosecond() % 1000 != 0
    {
        return Err(laravel::abort(422));
    }
    let mut keys = std::collections::HashSet::new();
    for window in &delivery.windows {
        validate(window, delivery.generated_at)?;
        if !keys.insert((&window.entity_key, window.starts_at)) {
            return Err(laravel::abort(422));
        }
    }
    db::transaction_with_attempts(3, async |_| {
        db::query!("SELECT id FROM sources WHERE id={source} AND archived_at IS NULL FOR UPDATE")
            .scalar::<i64>().await?.or_abort(401)?;
        db::query!("SELECT id FROM source_epochs WHERE source_id={source} AND epoch_key={delivery.epoch_key}")
            .scalar::<i64>().await?.or_abort(422)?;
        let windows = serde_json::to_value(&delivery.windows)?;
        let known = db::query!("SELECT count(*) FROM jsonb_to_recordset({windows}::jsonb) AS w(entity_key text,unit text)
            JOIN sensors s ON s.source_id={source} AND s.entity_key=w.entity_key
            WHERE w.unit=CASE s.metric WHEN 'temperature' THEN '°C' ELSE '%' END")
            .scalar::<i64>().await?.unwrap_or(0);
        if known != delivery.windows.len() as i64 { return Err(laravel::abort(422)); }
        let conflict=db::query!("SELECT EXISTS(SELECT 1 FROM jsonb_to_recordset({windows}::jsonb) AS w(
            entity_key text,starts_at timestamptz,sample_count bigint,numeric_count bigint,value_sum text,minimum text,maximum text,
            first_observed_at timestamptz,last_observed_at timestamptz)
            JOIN sensors s ON s.source_id={source} AND s.entity_key=w.entity_key
            JOIN sensor_reading_windows old ON old.sensor_id=s.id AND old.starts_at=w.starts_at
            WHERE old.lane={delivery.lane} AND old.generated_at={delivery.generated_at}
            AND (old.sample_count,old.numeric_count,old.value_sum,old.minimum,old.maximum,old.first_observed_at,old.last_observed_at)
                IS DISTINCT FROM (w.sample_count,w.numeric_count,w.value_sum::numeric,w.minimum::numeric,w.maximum::numeric,
                    w.first_observed_at,w.last_observed_at))").scalar::<bool>().await?.unwrap_or(false);
        if conflict { return Err(laravel::abort(409)); }
        db::query!("WITH changed AS (INSERT INTO sensor_reading_windows(sensor_id,starts_at,sample_count,numeric_count,value_sum,
                minimum,maximum,first_observed_at,last_observed_at,lane,generated_at)
            SELECT s.id,w.starts_at,w.sample_count,w.numeric_count,w.value_sum::numeric,w.minimum::numeric,w.maximum::numeric,
                w.first_observed_at,w.last_observed_at,{delivery.lane},{delivery.generated_at}
            FROM jsonb_to_recordset({windows}::jsonb) AS w(entity_key text,starts_at timestamptz,sample_count bigint,
                numeric_count bigint,value_sum text,minimum text,maximum text,first_observed_at timestamptz,last_observed_at timestamptz)
            JOIN sensors s ON s.source_id={source} AND s.entity_key=w.entity_key
            ORDER BY s.id,w.starts_at
            ON CONFLICT(sensor_id,starts_at) DO UPDATE SET sample_count=EXCLUDED.sample_count,numeric_count=EXCLUDED.numeric_count,
                value_sum=EXCLUDED.value_sum,minimum=EXCLUDED.minimum,maximum=EXCLUDED.maximum,
                first_observed_at=EXCLUDED.first_observed_at,last_observed_at=EXCLUDED.last_observed_at,
                lane=EXCLUDED.lane,generated_at=EXCLUDED.generated_at,
                revision=sensor_reading_windows.revision + CASE WHEN
                    (sensor_reading_windows.sample_count,sensor_reading_windows.numeric_count,sensor_reading_windows.value_sum,
                    sensor_reading_windows.minimum,sensor_reading_windows.maximum,sensor_reading_windows.first_observed_at,
                    sensor_reading_windows.last_observed_at)
                    IS DISTINCT FROM (EXCLUDED.sample_count,EXCLUDED.numeric_count,EXCLUDED.value_sum,EXCLUDED.minimum,EXCLUDED.maximum,
                        EXCLUDED.first_observed_at,EXCLUDED.last_observed_at) THEN 1 ELSE 0 END
             WHERE (
                (sensor_reading_windows.lane<>EXCLUDED.lane AND sensor_reading_windows.numeric_count=0 AND EXCLUDED.numeric_count>0)
                OR (sensor_reading_windows.lane='history' AND EXCLUDED.lane='live' AND EXCLUDED.numeric_count>0)
                OR (sensor_reading_windows.lane=EXCLUDED.lane
                    AND sensor_reading_windows.generated_at < EXCLUDED.generated_at
                    AND EXCLUDED.numeric_count >= sensor_reading_windows.numeric_count
                    AND EXCLUDED.sample_count >= sensor_reading_windows.sample_count))
            RETURNING sensor_id,starts_at,OLD.revision AS previous,NEW.revision AS current_revision),
            affected AS (SELECT i.chamber_id,min(c.starts_at) AS since FROM changed c
            JOIN LATERAL (SELECT id FROM sensor_mapping_revisions WHERE sensor_id=c.sensor_id AND sealed_at IS NOT NULL
                ORDER BY revision DESC LIMIT 1) r ON true
            JOIN sensor_mapping_intervals i ON i.revision_id=r.id AND (i.starts_at IS NULL OR i.starts_at<c.starts_at+interval '5 minutes')
                AND (i.ends_at IS NULL OR i.ends_at>c.starts_at)
            WHERE c.previous IS DISTINCT FROM c.current_revision GROUP BY i.chamber_id),
            locked AS MATERIALIZED (SELECT w.*,a.since FROM affected a JOIN deviation_work w USING(chamber_id)
                ORDER BY w.chamber_id FOR UPDATE OF w)
            SELECT request_evaluation(chamber_id,since) FROM locked WHERE leased_until IS NOT NULL OR since<evaluated_through")
            .statement().await?;
        Ok(json!({"protocol_version":POLICY,"source_id":source,"epoch_key":delivery.epoch_key,
            "generated_at":delivery.generated_at,"lane":delivery.lane,"window_count":delivery.windows.len(),"stored":true,
            "payload_sha256":hex::encode(Sha256::digest(payload))}))
    }).await
}

fn validate(window: &Window, generated: Timestamp) -> laravel::Result<()> {
    let decimal = |text: &str| -> laravel::Result<Decimal> {
        if text.len() > 1024 {
            return Err(laravel::abort(422));
        }
        text.parse().map_err(|_| laravel::abort(422))
    };
    let sum = decimal(&window.value_sum)?;
    let minimum = window.minimum.as_deref().map(decimal).transpose()?;
    let maximum = window.maximum.as_deref().map(decimal).transpose()?;
    let end = window.starts_at.checked_add(SECONDS.seconds())?;
    if window.entity_key.trim().is_empty()
        || window.entity_key.len() > 255
        || window
            .starts_at
            .as_nanosecond()
            .rem_euclid(i128::from(SECONDS) * 1_000_000_000)
            != 0
        || end > generated
        || window.sample_count <= 0
        || window.numeric_count < 0
        || window.numeric_count > window.sample_count
        || window.first_observed_at < window.starts_at
        || window.first_observed_at > window.last_observed_at
        || window.last_observed_at >= end
        || window.first_observed_at.as_nanosecond() % 1000 != 0
        || window.last_observed_at.as_nanosecond() % 1000 != 0
    {
        return Err(laravel::abort(422));
    }
    match (window.numeric_count, minimum, maximum) {
        (0, None, None) if sum == Decimal::from(0) => (),
        (n, Some(low), Some(high))
            if n > 0
                && low <= high
                && sum >= low.clone() * Decimal::from(n)
                && sum <= high.clone() * Decimal::from(n) => {}
        _ => return Err(laravel::abort(422)),
    }
    Ok(())
}
