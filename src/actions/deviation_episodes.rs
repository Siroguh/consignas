use laravel::{db, prelude::*, time::Timestamp};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    alert_rules::{self, Response},
    conditions::{self, Interval},
    deviation_context::Context,
    sensor_coverage,
};
use crate::models::Sensor;

const MINUTE: i64 = 60_000_000;

#[derive(Serialize)]
pub struct Episode {
    pub scope_key: String,
    pub lot_id: Option<i64>,
    pub sensor_id: Option<i64>,
    pub condition: String,
    pub severity: String,
    pub open_incident: bool,
    pub title: String,
    pub metric: String,
    pub mode: String,
    pub duration_microseconds: i64,
    pub window_microseconds: Option<i64>,
    pub starts_at: Timestamp,
    pub replay_from: Timestamp,
    pub exposure_digest: String,
    #[serde(skip)]
    pub previous_digest: Option<String>,
    pub ends_at: Timestamp,
    pub threshold_at: Timestamp,
    pub active: bool,
    pub measured_microseconds: i64,
    pub unknown_microseconds: i64,
    pub rule: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority: Option<Value>,
}

struct Series<'a> {
    scope: &'a str,
    metric: &'a str,
    condition: &'a str,
    lot: Option<i64>,
    sensor: Option<i64>,
    duration: i64,
    window: Option<i64>,
    response: &'a Response,
    rule: Value,
    open: bool,
}

impl Series<'_> {
    fn evaluate(
        &self,
        intervals: &[Interval],
        through: Timestamp,
        previous: Option<Timestamp>,
        results: &mut Vec<Episode>,
    ) -> laravel::Result<()> {
        let evaluation = conditions::with_recovery(
            intervals,
            self.duration,
            self.window,
            i64::from(self.response.recovery_minutes) * MINUTE,
        )?;
        for (spans, uncertain) in [(evaluation.confirmed, false), (evaluation.uncertain, true)] {
            for span in spans {
                let metric = if self.metric == "temperature" {
                    "Temperatura"
                } else {
                    "Humedad"
                };
                let title = if uncertain {
                    format!("{metric}: exposición incierta")
                } else {
                    self.response.title.clone().unwrap_or_else(|| match self.condition {
                        "missing" => format!("{metric}: falta de cobertura"),
                        "invalid" => format!("{metric}: muestras inválidas"),
                        _ => format!("{metric} fuera de rango"),
                    })
                };
                results.push(Episode {
                    scope_key: if uncertain {
                        format!("uncertain:{}", self.scope)
                    } else {
                        self.scope.into()
                    },
                    lot_id: self.lot,
                    sensor_id: self.sensor,
                    condition: if uncertain { "uncertain" } else { self.condition }.into(),
                    severity: if uncertain {
                        "warning".into()
                    } else {
                        self.response.severity.clone()
                    },
                    open_incident: !uncertain && self.response.open_incident,
                    title,
                    metric: self.metric.into(),
                    mode: if self.window.is_some() {
                        "cumulative"
                    } else {
                        "continuous"
                    }
                    .into(),
                    duration_microseconds: self.duration,
                    window_microseconds: self.window,
                    starts_at: span.from,
                    replay_from: span.replay_from,
                    exposure_digest: exposure_digest(intervals, span.from, span.to),
                    previous_digest: previous
                        .filter(|&t| span.from < t && t < span.to)
                        .map(|t| exposure_digest(intervals, span.from, t)),
                    ends_at: span.to,
                    threshold_at: span.threshold_at,
                    active: self.open && span.continuing && span.to == through,
                    measured_microseconds: span.measured_microseconds,
                    unknown_microseconds: span.unknown_microseconds,
                    rule: self.rule.clone(),
                    authority: None,
                });
            }
        }
        Ok(())
    }
}

// Compare the already published part even if new measurements offset a correction.
fn exposure_digest(intervals: &[Interval], from: Timestamp, to: Timestamp) -> String {
    let first = intervals.partition_point(|v| v.to <= from);
    let mut digest = Sha256::new();
    let mut previous = None;
    for v in intervals[first..].iter().take_while(|v| v.from < to) {
        if previous != Some(v.state) {
            digest.update(v.from.max(from).as_nanosecond().to_be_bytes());
            digest.update([v.state as u8]);
            previous = Some(v.state);
        }
    }
    digest.update(to.as_nanosecond().to_be_bytes());
    hex::encode(digest.finalize())
}

pub fn calculate(context: &Context, through: Timestamp, previous: Option<Timestamp>) -> laravel::Result<Vec<Episode>> {
    let mut results = vec![];
    for (scope, stream) in &context.streams {
        let intervals: Vec<_> = stream
            .intervals
            .iter()
            .map(|v| Interval {
                from: v.from,
                to: v.to,
                state: v.state,
            })
            .collect();
        let start = results.len();
        Series {
            scope,
            metric: &stream.metric,
            condition: "plan_outside",
            lot: Some(stream.lot_id),
            sensor: None,
            duration: stream.rule.duration_microseconds,
            window: stream.rule.window_microseconds,
            response: &stream.rule.response,
            rule: json!(stream.rule),
            open: stream.open_at_end,
        }
        .evaluate(&intervals, through, previous, &mut results)?;
        for episode in &mut results[start..] {
            episode.authority = Some(
                context
                    .authority
                    .for_episode(stream, episode.starts_at, episode.ends_at),
            );
        }
    }
    Ok(results)
}

#[derive(db::FromRow)]
struct Placement {
    id: i64,
    sensor_id: i64,
    metric: String,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
}

pub async fn sensors(
    chamber: i64,
    since: Option<Timestamp>,
    through: Timestamp,
    previous: Option<Timestamp>,
    results: &mut Vec<Episode>,
) -> laravel::Result<bool> {
    let versions = alert_rules::versions(chamber, since).await?;
    if versions.is_empty() {
        return Ok(false);
    }
    let placements=db::query!("SELECT i.id,r.sensor_id,s.metric,i.starts_at,i.ends_at FROM sensors s JOIN LATERAL
        (SELECT id,sensor_id FROM sensor_mapping_revisions WHERE sensor_id=s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        JOIN sensor_mapping_intervals i ON i.revision_id=r.id WHERE i.chamber_id={chamber} AND i.certainty<>'uncertain' ORDER BY i.id").select_as::<Placement>().await?;
    let mut ongoing = false;
    for version in versions {
        let until = version.until.unwrap_or(through).min(through);
        ongoing |= version.effective_at > through || (version.until.is_none() && !version.rules.is_empty());
        for placement in &placements {
            let rules: Vec<_> = version
                .rules
                .iter()
                .filter(|r| r.metric == placement.metric && r.sensor_id.is_none_or(|id| id == placement.sensor_id))
                .collect();
            let from = version
                .effective_at
                .max(since.unwrap_or(Timestamp::MIN))
                .max(placement.starts_at.unwrap_or(Timestamp::MIN));
            let to = until.min(placement.ends_at.unwrap_or(until));
            if rules.is_empty() || from >= to {
                continue;
            }
            let sensor = Sensor::find_or_fail(placement.sensor_id).await?;
            let mut cursor = from;
            let mut coverage = vec![];
            while cursor < to {
                let end = conditions::closed_at(cursor)?.checked_add(720.hours())?.min(to);
                coverage.extend(sensor_coverage::calculate(&sensor, cursor, end).await?.intervals);
                cursor = end;
            }
            for rule in rules {
                let predicate = rule.predicate()?;
                let mut intervals = vec![];
                for v in &coverage {
                    intervals.push(Interval {
                        from: v.from,
                        to: v.to,
                        state: predicate.classify(v)?,
                    });
                }
                let scope = format!("sensor:{chamber}:{}:{}:{}", sensor.id, version.id, rule.key);
                Series {
                    scope: &scope,
                    metric: &rule.metric,
                    condition: &rule.condition,
                    lot: None,
                    sensor: Some(sensor.id),
                    duration: i64::from(rule.duration_minutes) * MINUTE,
                    window: rule.window_minutes.map(|v| i64::from(v) * MINUTE),
                    response: &rule.response,
                    rule: json!({"version_id":version.id,"mapping_id":placement.id,"definition":rule}),
                    open: version.until.is_none_or(|at| at > through)
                        && placement.ends_at.is_none_or(|at| at > through),
                }
                .evaluate(&intervals, through, previous, results)?;
            }
        }
    }
    Ok(ongoing)
}
