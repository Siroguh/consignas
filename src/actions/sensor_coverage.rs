use laravel::db;

use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::Sensor;

const MAX_WINDOW_MICROSECONDS: i128 = 31 * 24 * 3600 * 1_000_000;

pub async fn quality(source: i64, sensor: Option<i64>, from: Timestamp, to: Timestamp) -> laravel::Result<Value> {
    let data=db::query!("WITH problems AS (
        SELECT s.id,s.entity_key,t,CASE WHEN w.id IS NULL THEN 'missing' WHEN w.numeric_count=0 THEN 'invalid' ELSE 'mixed' END AS reason
        FROM sensors s CROSS JOIN generate_series({from}::timestamptz,{to}::timestamptz-interval '5 minutes',interval '5 minutes') t
        LEFT JOIN sensor_reading_windows w ON w.sensor_id=s.id AND w.starts_at=t
        WHERE s.source_id={source} AND (({sensor}::bigint IS NULL AND s.archived_at IS NULL) OR s.id={sensor})
            AND (w.id IS NULL OR w.numeric_count<w.sample_count)
        ), grouped AS (
            SELECT *,t-row_number() OVER(PARTITION BY id,reason ORDER BY t)*interval '5 minutes' AS block FROM problems
        ) SELECT jsonb_build_object('sensor_id',id,'entity_key',entity_key,'reason',reason,'from',min(t),'to',max(t)+interval '5 minutes',
            'windows',count(*),'needs_recovery',reason<>'mixed') FROM grouped GROUP BY id,entity_key,reason,block ORDER BY id,min(t)")
        .select_as::<Value>().await?;
    Ok(json!({"source_id":source,"from":from,"to":to,"data":data}))
}

#[derive(Clone, Serialize)]
pub struct Coverage {
    sensor_id: i64,
    metric: String,
    policy_version: &'static str,
    max_silence_seconds: i64,
    time_basis: &'static str,
    interval_bounds: &'static str,
    from: Timestamp,
    to: Timestamp,
    calculated_at: Timestamp,
    covered_microseconds: i64,
    missing_microseconds: i64,
    pub intervals: Vec<Interval>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub summary_ids: Vec<i64>,
}

#[derive(Clone, Serialize)]
pub struct Interval {
    pub from: Timestamp,
    pub to: Timestamp,
    pub duration_microseconds: i64,
    pub state: &'static str,
    pub reason: Option<&'static str>,
    pub numeric_value: Option<String>,
    pub unit: Option<String>,
    pub observed_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
}

pub async fn calculate(sensor: &Sensor, from: Timestamp, to: Timestamp) -> laravel::Result<Coverage> {
    let calculated_at = laravel::now().timestamp();
    let duration = (to.as_nanosecond() - from.as_nanosecond()) / 1000;
    if from >= to
        || to > calculated_at
        || duration > MAX_WINDOW_MICROSECONDS
        || from.as_nanosecond() % 1000 != 0
        || to.as_nanosecond() % 1000 != 0
    {
        invalid!(from => "Choose a past interval of at most 31 days, with microsecond precision.");
    }
    let to = to.min(super::conditions::closed_at(calculated_at)?);
    let from = from.min(to);
    let rows = db::query!(
        "SELECT id,revision,starts_at,ends_at,first_observed_at,last_observed_at,sample_count,numeric_count,
        invalid_count,mean::text AS mean,minimum::text AS minimum,maximum::text AS maximum,unit
        FROM sensor_reading_window_values WHERE sensor_id={sensor.id} AND starts_at<{to} AND starts_at>{from} - interval '5 minutes' AND ends_at>{from}
            AND ends_at<={calculated_at} ORDER BY starts_at,id"
    )
    .select_as::<Summary>()
    .await?;
    let mut intervals = vec![];
    let mut cursor = from;
    let mut summary_ids = vec![];
    for row in rows {
        let start = row.starts_at.max(from);
        let end = row.ends_at.min(to);
        if cursor < start {
            intervals.push(interval(cursor, start, Some("no_readings_in_window")));
        }
        let reason = if start != row.starts_at || end != row.ends_at {
            Some("partial_aggregate_window")
        } else if row.numeric_count == 0 {
            Some("invalid_readings_in_window")
        } else {
            None
        };
        let mut item = interval(start, end, reason);
        item.numeric_value = if reason.is_none() { row.mean.clone() } else { None };
        item.unit = Some(row.unit.clone());
        item.observed_at = Some(row.first_observed_at);
        item.summary = Some(serde_json::to_value(&row)?);
        summary_ids.push(row.id);
        intervals.push(item);
        cursor = end;
    }
    if cursor < to {
        intervals.push(interval(cursor, to, Some("no_readings_in_window")));
    }
    let covered_microseconds = intervals
        .iter()
        .filter(|i| i.state == "covered")
        .map(|i| i.duration_microseconds)
        .sum();
    let missing_microseconds = intervals
        .iter()
        .filter(|i| i.state == "missing")
        .map(|i| i.duration_microseconds)
        .sum();
    Ok(Coverage {
        sensor_id: sensor.id,
        metric: sensor.metric.clone(),
        policy_version: super::reading_windows::POLICY,
        max_silence_seconds: 300,
        time_basis: "observed_at",
        interval_bounds: "[from,to)",
        from,
        to,
        calculated_at,
        covered_microseconds,
        missing_microseconds,
        intervals,
        summary_ids,
    })
}

fn interval(from: Timestamp, to: Timestamp, reason: Option<&'static str>) -> Interval {
    Interval {
        from,
        to,
        duration_microseconds: ((to.as_nanosecond() - from.as_nanosecond()) / 1000) as i64,
        state: if reason.is_some() { "missing" } else { "covered" },
        reason,
        numeric_value: None,
        unit: None,
        observed_at: None,
        summary: None,
    }
}

#[derive(db::FromRow, Serialize)]
struct Summary {
    id: i64,
    revision: i64,
    starts_at: Timestamp,
    ends_at: Timestamp,
    first_observed_at: Timestamp,
    last_observed_at: Timestamp,
    sample_count: i64,
    numeric_count: i64,
    invalid_count: i64,
    mean: Option<String>,
    minimum: Option<String>,
    maximum: Option<String>,
    unit: String,
}
