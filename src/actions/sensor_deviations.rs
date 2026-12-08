use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::Sensor;

use super::{production_commands::decimal, sensor_coverage};

pub const POLICY_VERSION: &str = "inclusive-continuous-missing-outside-v1";
pub const DEFAULT_DURATION_HOURS: &str = "8";

#[derive(Serialize)]
pub struct Limits {
    pub minimum: String,
    pub maximum: String,
    pub duration_hours: String,
}

#[derive(Serialize)]
pub struct Evaluation {
    pub policy_version: &'static str,
    pub mode: &'static str,
    pub bounds: &'static str,
    pub missing_policy: &'static str,
    pub scope: &'static str,
    pub limits: Limits,
    pub threshold_microseconds: i64,
    pub within_range_microseconds: i64,
    pub measured_outside_microseconds: i64,
    pub assumed_outside_microseconds: i64,
    pub outside_microseconds: i64,
    pub coverage: sensor_coverage::Coverage,
    pub intervals: Vec<Classification>,
    pub episodes: Vec<Episode>,
}

#[derive(Serialize)]
pub struct Classification {
    pub coverage_interval: usize,
    pub state: &'static str,
}

#[derive(Serialize)]
pub struct Episode {
    pub from: Timestamp,
    pub to: Timestamp,
    pub duration_microseconds: i64,
    pub measured_outside_microseconds: i64,
    pub assumed_outside_microseconds: i64,
    pub threshold_reached_at: Option<Timestamp>,
    pub left_censored: bool,
    pub right_censored: bool,
    pub first_interval: usize,
    pub last_interval: usize,
}

pub async fn calculate(sensor: &Sensor, from: Timestamp, to: Timestamp, limits: Limits) -> laravel::Result<Evaluation> {
    let minimum = decimal(&limits.minimum, "minimum")?;
    let maximum = decimal(&limits.maximum, "maximum")?;
    if minimum > maximum {
        invalid!(maximum => "Maximum must be at least minimum.");
    }
    if sensor.metric == "humidity" && (minimum < Decimal::from(0) || maximum > Decimal::from(100)) {
        invalid!(minimum => "Humidity limits must be between 0 and 100 percent.");
    }
    let threshold = decimal(&limits.duration_hours, "duration_hours")? * Decimal::from(3_600_000_000_i64);
    let threshold_microseconds = match threshold.to_i64() {
        Some(value) if value > 0 && threshold.is_integer() => value,
        _ => invalid!(duration_hours => "Use a positive duration representable in whole microseconds."),
    };
    let coverage = sensor_coverage::calculate(sensor, from, to).await?;
    let mut result = Evaluation {
        policy_version: POLICY_VERSION,
        mode: "continuous",
        bounds: "inclusive",
        missing_policy: "assume_outside_range",
        scope: "requested_sensor_window",
        limits,
        threshold_microseconds,
        within_range_microseconds: 0,
        measured_outside_microseconds: 0,
        assumed_outside_microseconds: 0,
        outside_microseconds: 0,
        coverage,
        intervals: vec![],
        episodes: vec![],
    };
    let mut current: Option<Episode> = None;
    for (index, interval) in result.coverage.intervals.iter().enumerate() {
        let value = interval
            .numeric_value
            .as_deref()
            .map(str::parse::<Decimal>)
            .transpose()?;
        let missing = interval.state == "missing";
        let outside = missing || value.as_ref().is_some_and(|value| *value < minimum || *value > maximum);
        let state = match (outside, missing) {
            (_, true) => "missing_assumed_outside",
            (true, false) => "measured_outside",
            (false, false) => "within_range",
        };
        result.intervals.push(Classification {
            coverage_interval: index,
            state,
        });
        if !outside {
            result.within_range_microseconds += interval.duration_microseconds;
            if let Some(episode) = current.take() {
                result.episodes.push(episode);
            }
            continue;
        }
        let episode = current.get_or_insert(Episode {
            from: interval.from,
            to: interval.to,
            duration_microseconds: 0,
            measured_outside_microseconds: 0,
            assumed_outside_microseconds: 0,
            threshold_reached_at: None,
            left_censored: interval.from == from,
            right_censored: false,
            first_interval: index,
            last_interval: index,
        });
        episode.to = interval.to;
        episode.last_interval = index;
        episode.duration_microseconds += interval.duration_microseconds;
        if missing {
            episode.assumed_outside_microseconds += interval.duration_microseconds;
            result.assumed_outside_microseconds += interval.duration_microseconds;
        } else {
            episode.measured_outside_microseconds += interval.duration_microseconds;
            result.measured_outside_microseconds += interval.duration_microseconds;
        }
        if episode.duration_microseconds >= threshold_microseconds && episode.threshold_reached_at.is_none() {
            episode.threshold_reached_at = Some(episode.from.checked_add(threshold_microseconds.microseconds())?);
        }
    }
    if let Some(mut episode) = current {
        episode.right_censored = true;
        result.episodes.push(episode);
    }
    result.outside_microseconds = result.measured_outside_microseconds + result.assumed_outside_microseconds;
    Ok(result)
}
