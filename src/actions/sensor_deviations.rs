use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::Sensor;

use super::{
    conditions::{self, Span, State},
    production_commands::decimal,
    sensor_coverage,
};

pub const POLICY_VERSION: &str = "inclusive-continuous-unknown-v2";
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
    pub unknown_microseconds: i64,
    pub coverage: sensor_coverage::Coverage,
    pub intervals: Vec<Classification>,
    pub episodes: Vec<Span>,
    pub uncertain: Vec<Span>,
}

#[derive(Serialize)]
pub struct Classification {
    pub coverage_interval: usize,
    pub state: State,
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
        missing_policy: "unknown",
        scope: "requested_sensor_window",
        limits,
        threshold_microseconds,
        within_range_microseconds: 0,
        measured_outside_microseconds: 0,
        unknown_microseconds: 0,
        coverage,
        intervals: vec![],
        episodes: vec![],
        uncertain: vec![],
    };
    let mut series = vec![];
    for (index, interval) in result.coverage.intervals.iter().enumerate() {
        let value = interval
            .numeric_value
            .as_deref()
            .map(str::parse::<Decimal>)
            .transpose()?;
        let state = State::classify(value.as_ref(), &minimum, &maximum);
        series.push(conditions::Interval {
            from: interval.from,
            to: interval.to,
            state,
        });
        result.intervals.push(Classification {
            coverage_interval: index,
            state,
        });
        match state {
            State::WithinRange => result.within_range_microseconds += interval.duration_microseconds,
            State::Unknown => result.unknown_microseconds += interval.duration_microseconds,
            State::MeasuredOutside => result.measured_outside_microseconds += interval.duration_microseconds,
        }
    }
    let evaluation = conditions::evaluate(&series, threshold_microseconds, None)?;
    result.episodes = evaluation.confirmed;
    result.uncertain = evaluation.uncertain;
    Ok(result)
}
