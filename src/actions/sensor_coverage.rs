use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::models::Sensor;

use super::observation_numeric;

pub const POLICY_VERSION: &str = "observed-time-one-hour-reviewed-evidence-v2";
pub const MAX_SILENCE_SECONDS: i64 = 3600;
const MAX_REPORTS: usize = 10_000;
const MAX_WINDOW_MICROSECONDS: i128 = 31 * 24 * 3600 * 1_000_000;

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
    pub unplaced_report_count: i64,
    unplaced_report_scope: &'static str,
    pub intervals: Vec<Interval>,
    pub retained_evidence: Vec<Evidence>,
    pub identity_resolution_ids: Vec<i64>,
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
    pub evidence: Vec<Evidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Evidence {
    pub reading_id: i64,
    pub variant_id: i64,
    pub observation_id: Option<i64>,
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
    match super::reading_windows::mode(sensor.source_id).await?.as_deref() {
        Some("five_minute") => return summarized(sensor, from, to, calculated_at).await,
        Some(_) => return Err(laravel::abort(503)),
        None => (),
    }
    let lookback = from
        .checked_sub(MAX_SILENCE_SECONDS.seconds())
        .map_err(|_| laravel::abort(422))?;
    let take = (MAX_REPORTS + 1) as i64;
    let data = db::query!(
        "WITH RECURSIVE time_candidates AS (
            SELECT v.id FROM reading_variants v JOIN readings r ON r.id = v.reading_id
            WHERE r.sensor_id = {sensor.id} AND (v.observed_at IS NULL OR (v.observed_at >= {lookback} AND v.observed_at < {to}))
            UNION
            SELECT o.variant_id FROM observation_versions o JOIN readings r ON r.id = o.reading_id
            WHERE r.sensor_id = {sensor.id} AND (o.observed_at IS NULL OR (o.observed_at >= {lookback} AND o.observed_at < {to}))
        ), identity_pairs AS MATERIALIZED (
            SELECT * FROM current_report_identity_resolutions WHERE sensor_id = {sensor.id}
        ), related_readings(id) AS (
            SELECT origin.reading_id FROM time_candidates c JOIN reading_variants origin ON origin.id = c.id
            UNION
            SELECT CASE WHEN d.left_reading_id = p.id THEN d.right_reading_id ELSE d.left_reading_id END
            FROM related_readings p JOIN identity_pairs d ON p.id IN (d.left_reading_id,d.right_reading_id)
        ), candidates AS (
            SELECT v.id FROM reading_variants v WHERE v.reading_id IN (SELECT id FROM related_readings)
        ), evidence AS MATERIALIZED (
            SELECT r.id AS reading_id, v.id AS variant_id, o.id AS observation_id,
                CASE WHEN o.id IS NULL THEN v.observed_at ELSE o.observed_at END AS observed_at,
                o.value_status, o.numeric_value::text AS numeric_value, o.unit,o.quality,COALESCE(o.excluded,false) AS excluded,
                EXISTS(SELECT 1 FROM effective_report_identity_resolutions d WHERE d.duplicate_reading_id = r.id AND d.applicable) AS duplicate,
                EXISTS(SELECT 1 FROM reading_variants other LEFT JOIN LATERAL (
                    SELECT excluded FROM observation_versions WHERE variant_id = other.id ORDER BY revision DESC LIMIT 1) reviewed ON true
                    WHERE other.reading_id = r.id AND other.id <> v.id AND NOT COALESCE(reviewed.excluded,false)) AS conflicted
            FROM candidates c JOIN reading_variants v ON v.id = c.id JOIN readings r ON r.id = v.reading_id
            LEFT JOIN LATERAL (SELECT id, observed_at, value_status, numeric_value, unit,quality,excluded
                FROM observation_versions WHERE variant_id = v.id ORDER BY revision DESC LIMIT 1) o ON true
            WHERE r.sensor_id = {sensor.id}
        ), windowed AS (
            SELECT * FROM evidence WHERE observed_at >= {lookback} AND observed_at < {to} AND NOT excluded AND NOT duplicate
            ORDER BY observed_at, variant_id LIMIT {take}
        )
        SELECT jsonb_build_object('unplaced_report_count', (SELECT count(*) FROM evidence WHERE observed_at IS NULL AND NOT excluded AND NOT duplicate),
            'retained_evidence',COALESCE((SELECT jsonb_agg(jsonb_build_object('reading_id',e.reading_id,'variant_id',e.variant_id,'observation_id',e.observation_id) ORDER BY e.variant_id)
                FROM (SELECT * FROM evidence ORDER BY variant_id LIMIT {take}) e),'[]'::jsonb),
            'identity_resolution_ids',COALESCE((SELECT jsonb_agg(id ORDER BY id) FROM identity_pairs
                WHERE left_reading_id IN (SELECT id FROM related_readings)),'[]'::jsonb),
            'reports', COALESCE((SELECT jsonb_agg(to_jsonb(w) ORDER BY observed_at, variant_id) FROM windowed w), '[]'::jsonb))"
    ).scalar::<Value>().await?.or_abort(500)?;
    let input: Input = serde_json::from_value(data)?;
    if input.reports.len() > MAX_REPORTS || input.retained_evidence.len() > MAX_REPORTS {
        invalid!(from => "Too many reports for one coverage calculation; choose a shorter interval.");
    }
    let intervals = intervals(&input.reports, &sensor.metric, from, to)?;
    let covered_microseconds = intervals
        .iter()
        .filter(|interval| interval.state == "covered")
        .map(|interval| interval.duration_microseconds)
        .sum();
    let missing_microseconds = intervals
        .iter()
        .filter(|interval| interval.state == "missing")
        .map(|interval| interval.duration_microseconds)
        .sum();
    Ok(Coverage {
        sensor_id: sensor.id,
        metric: sensor.metric.clone(),
        policy_version: POLICY_VERSION,
        max_silence_seconds: MAX_SILENCE_SECONDS,
        time_basis: "observed_at",
        interval_bounds: "[from,to)",
        from,
        to,
        calculated_at,
        covered_microseconds,
        missing_microseconds,
        unplaced_report_count: input.unplaced_report_count,
        unplaced_report_scope: "sensor_history",
        intervals,
        retained_evidence: input.retained_evidence,
        identity_resolution_ids: input.identity_resolution_ids,
        summary_ids: vec![],
    })
}

fn intervals(reports: &[Report], metric: &str, from: Timestamp, to: Timestamp) -> laravel::Result<Vec<Interval>> {
    let mut result = Vec::new();
    let first = reports.first().map_or(to, |report| report.observed_at.min(to));
    if first > from {
        result.push(interval(from, first, &[], Some("no_recent_reading")));
    }
    let mut remaining = reports;
    while let Some(first) = remaining.first() {
        let length = remaining
            .iter()
            .take_while(|report| report.observed_at == first.observed_at)
            .count();
        let (group, rest) = remaining.split_at(length);
        let start = first.observed_at.max(from);
        let end = rest.first().map_or(to, |report| report.observed_at.min(to));
        let expires = first.observed_at.checked_add(MAX_SILENCE_SECONDS.seconds())?;
        if start < end.min(expires) {
            result.push(interval(start, end.min(expires), group, missing_reason(group, metric)));
        }
        if start.max(expires) < end {
            result.push(interval(start.max(expires), end, group, Some("no_recent_reading")));
        }
        remaining = rest;
    }
    Ok(result)
}

fn missing_reason(group: &[Report], metric: &str) -> Option<&'static str> {
    if group.iter().any(|report| report.conflicted) {
        return Some("conflicting_report");
    }
    if group.iter().any(|report| report.observation_id.is_none()) {
        return Some("pending_interpretation");
    }
    if group.iter().any(|report| report.quality.as_deref() == Some("disputed")) {
        return Some("disputed_observation");
    }
    for (status, reason) in [
        ("unavailable", "unavailable"),
        ("unknown", "unknown"),
        ("invalid", "invalid_value"),
    ] {
        if group
            .iter()
            .any(|report| report.value_status.as_deref() == Some(status))
        {
            return Some(reason);
        }
    }
    if group.iter().any(|report| report.numeric_value.is_none()) {
        return Some("invalid_value");
    }
    let unit = match metric {
        "temperature" => "°C",
        "humidity" => "%",
        _ => return Some("unsupported_metric"),
    };
    if group.iter().any(|report| report.unit.as_deref() != Some(unit)) {
        return Some("unsupported_unit");
    }
    let first = group.first()?.numeric_value.as_ref();
    if group.iter().any(|report| report.numeric_value.as_ref() != first) {
        return Some("ambiguous_timestamp");
    }
    None
}

fn interval(from: Timestamp, to: Timestamp, reports: &[Report], reason: Option<&'static str>) -> Interval {
    let first = reports.first();
    let usable = first.filter(|_| reason.is_none());
    Interval {
        from,
        to,
        duration_microseconds: ((to.as_nanosecond() - from.as_nanosecond()) / 1000) as i64,
        state: if reason.is_some() { "missing" } else { "covered" },
        reason,
        numeric_value: usable
            .and_then(|report| report.numeric_value.as_ref())
            .map(ToString::to_string),
        unit: usable.and_then(|report| report.unit.clone()),
        observed_at: first.map(|report| report.observed_at),
        evidence: reports
            .iter()
            .map(|report| Evidence {
                reading_id: report.reading_id,
                variant_id: report.variant_id,
                observation_id: report.observation_id,
            })
            .collect(),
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
    conflicted: bool,
    unit: String,
}

async fn summarized(
    sensor: &Sensor,
    from: Timestamp,
    to: Timestamp,
    calculated_at: Timestamp,
) -> laravel::Result<Coverage> {
    let rows = db::query!(
        "SELECT id,revision,starts_at,ends_at,first_observed_at,last_observed_at,sample_count,numeric_count,
        invalid_count,mean::text AS mean,minimum::text AS minimum,maximum::text AS maximum,conflicted,unit
        FROM sensor_reading_window_values WHERE sensor_id={sensor.id} AND starts_at<{to} AND ends_at>{from}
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
            intervals.push(interval(cursor, start, &[], Some("no_readings_in_window")));
        }
        let reason = if row.conflicted {
            Some("conflicting_report")
        } else if row.invalid_count > 0 {
            Some("invalid_readings_in_window")
        } else if row.numeric_count == 0 {
            Some("no_numeric_readings")
        } else if start != row.starts_at || end != row.ends_at {
            Some("partial_aggregate_window")
        } else {
            None
        };
        let mut item = interval(start, end, &[], reason);
        item.numeric_value = if reason.is_none() { row.mean.clone() } else { None };
        item.unit = Some(row.unit.clone());
        item.observed_at = Some(row.first_observed_at);
        item.summary = Some(serde_json::to_value(&row)?);
        summary_ids.push(row.id);
        intervals.push(item);
        cursor = end;
    }
    if cursor < to {
        intervals.push(interval(cursor, to, &[], Some("no_readings_in_window")));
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
    let unplaced_report_count=db::query!("SELECT count(*) FROM reading_variants v JOIN readings r ON r.id=v.reading_id
        LEFT JOIN LATERAL(SELECT id,observed_at,excluded FROM observation_versions WHERE variant_id=v.id ORDER BY revision DESC LIMIT 1) o ON true
        WHERE r.sensor_id={sensor.id} AND (CASE WHEN o.id IS NULL THEN v.observed_at ELSE o.observed_at END) IS NULL
            AND NOT COALESCE(o.excluded,false)
            AND NOT EXISTS(SELECT 1 FROM effective_report_identity_resolutions d WHERE d.duplicate_reading_id=r.id AND d.applicable)")
        .scalar::<i64>().await?.unwrap_or(0);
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
        unplaced_report_count,
        unplaced_report_scope: "retained_unplaced_evidence",
        intervals,
        retained_evidence: vec![],
        identity_resolution_ids: vec![],
        summary_ids,
    })
}

#[derive(Deserialize)]
struct Input {
    reports: Vec<Report>,
    unplaced_report_count: i64,
    retained_evidence: Vec<Evidence>,
    identity_resolution_ids: Vec<i64>,
}

#[derive(Deserialize)]
struct Report {
    reading_id: i64,
    variant_id: i64,
    observation_id: Option<i64>,
    observed_at: Timestamp,
    value_status: Option<String>,
    #[serde(deserialize_with = "deserialize_usable_numeric_value")]
    numeric_value: Option<Decimal>,
    unit: Option<String>,
    conflicted: bool,
    quality: Option<String>,
}

fn deserialize_usable_numeric_value<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Decimal>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    // Historical unreadable numerics remain reports, producing invalid_value with their evidence IDs...
    Ok(text.and_then(|text| observation_numeric::parse(&text).ok()))
}
