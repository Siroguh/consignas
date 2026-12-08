use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::Sensor;

pub const POLICY_VERSION: &str = "observed-time-one-hour-v1";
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
}

#[derive(Clone, Serialize)]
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
    let lookback = from
        .checked_sub(MAX_SILENCE_SECONDS.seconds())
        .map_err(|_| laravel::abort(422))?;
    let take = (MAX_REPORTS + 1) as i64;
    let data = db::query!(
        "WITH candidates AS (
            SELECT v.id FROM reading_variants v JOIN readings r ON r.id = v.reading_id
            WHERE r.sensor_id = {sensor.id} AND (v.observed_at IS NULL OR (v.observed_at >= {lookback} AND v.observed_at < {to}))
            UNION
            SELECT o.variant_id FROM observation_versions o JOIN readings r ON r.id = o.reading_id
            WHERE r.sensor_id = {sensor.id} AND (o.observed_at IS NULL OR (o.observed_at >= {lookback} AND o.observed_at < {to}))
        ), evidence AS MATERIALIZED (
            SELECT r.id AS reading_id, v.id AS variant_id, o.id AS observation_id,
                CASE WHEN o.id IS NULL THEN v.observed_at ELSE o.observed_at END AS observed_at,
                o.value_status, o.numeric_value::text AS numeric_value, o.unit,
                EXISTS(SELECT 1 FROM reading_variants other WHERE other.reading_id = r.id AND other.id <> v.id) AS conflicted
            FROM candidates c JOIN reading_variants v ON v.id = c.id JOIN readings r ON r.id = v.reading_id
            LEFT JOIN LATERAL (SELECT id, observed_at, value_status, numeric_value, unit
                FROM observation_versions WHERE variant_id = v.id ORDER BY revision DESC LIMIT 1) o ON true
            WHERE r.sensor_id = {sensor.id}
        ), windowed AS (
            SELECT * FROM evidence WHERE observed_at >= {lookback} AND observed_at < {to}
            ORDER BY observed_at, variant_id LIMIT {take}
        )
        SELECT jsonb_build_object('unplaced_report_count', (SELECT count(*) FROM evidence WHERE observed_at IS NULL),
            'reports', COALESCE((SELECT jsonb_agg(to_jsonb(w) ORDER BY observed_at, variant_id) FROM windowed w), '[]'::jsonb))"
    ).scalar::<Value>().await?.or_abort(500)?;
    let input: Input = serde_json::from_value(data)?;
    if input.reports.len() > MAX_REPORTS {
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
    let unit = match metric {
        "temperature" => "°C",
        "humidity" => "%",
        _ => return Some("unsupported_metric"),
    };
    if group.iter().any(|report| report.unit.as_deref() != Some(unit)) {
        return Some("unsupported_unit");
    }
    let first = group.first()?.numeric_value.as_ref();
    if first.is_none() {
        return Some("invalid_value");
    }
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
    }
}

#[derive(Deserialize)]
struct Input {
    reports: Vec<Report>,
    unplaced_report_count: i64,
}

#[derive(Deserialize)]
struct Report {
    reading_id: i64,
    variant_id: i64,
    observation_id: Option<i64>,
    observed_at: Timestamp,
    value_status: Option<String>,
    numeric_value: Option<Decimal>,
    unit: Option<String>,
    conflicted: bool,
}
