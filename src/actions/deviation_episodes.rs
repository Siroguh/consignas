use std::collections::BTreeSet;

use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use super::deviation_context::{Context, Interval};

#[derive(Serialize)]
pub struct Episode {
    pub scope_key: String,
    pub lot_id: i64,
    pub metric: String,
    pub mode: String,
    pub duration_microseconds: i64,
    pub window_microseconds: Option<i64>,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    pub threshold_at: Timestamp,
    pub active: bool,
    pub measured_microseconds: i64,
    pub assumed_microseconds: i64,
    pub first_interval: usize,
    pub last_interval: usize,
}

pub fn calculate(context: &Context, through: Timestamp) -> laravel::Result<Vec<Episode>> {
    let mut results = Vec::new();
    for (scope, stream) in &context.streams {
        let mut offset = 0;
        while offset < stream.intervals.len() {
            let mut end = offset + 1;
            while end < stream.intervals.len() && stream.intervals[end - 1].to == stream.intervals[end].from {
                end += 1;
            }
            let intervals = &stream.intervals[offset..end];
            let spans = if let Some(window) = stream.rule.window_microseconds {
                cumulative(intervals, stream.rule.duration_microseconds, window)?
            } else {
                continuous(intervals, stream.rule.duration_microseconds)?
            };
            for (start, finish, threshold, continuing) in spans {
                let mut measured = 0;
                let mut assumed = 0;
                let mut first = None;
                let mut last = 0;
                for (index, interval) in intervals.iter().enumerate() {
                    let duration = micros(interval.from.max(start), interval.to.min(finish)).max(0);
                    if duration == 0 {
                        continue;
                    }
                    first.get_or_insert(offset + index);
                    last = offset + index;
                    match interval.state {
                        "measured_outside" => measured += duration,
                        "missing_assumed_outside" => assumed += duration,
                        _ => (),
                    }
                }
                results.push(Episode {
                    scope_key: scope.clone(),
                    lot_id: stream.lot_id,
                    metric: stream.metric.clone(),
                    mode: stream.rule.mode.clone(),
                    duration_microseconds: stream.rule.duration_microseconds,
                    window_microseconds: stream.rule.window_microseconds,
                    starts_at: start,
                    ends_at: finish,
                    threshold_at: threshold,
                    active: continuing && finish == through && stream.open_at_end,
                    measured_microseconds: measured,
                    assumed_microseconds: assumed,
                    first_interval: first.unwrap_or(offset),
                    last_interval: last,
                });
            }
            offset = end;
        }
    }
    Ok(results)
}

type Span = (Timestamp, Timestamp, Timestamp, bool);

fn continuous(intervals: &[Interval], duration: i64) -> laravel::Result<Vec<Span>> {
    let mut result = Vec::new();
    let mut start = None;
    for interval in intervals {
        if interval.state != "within_range" {
            start.get_or_insert(interval.from);
        } else if let Some(start) = start.take()
            && micros(start, interval.from) >= duration
        {
            result.push((start, interval.from, start.checked_add(duration.microseconds())?, false));
        }
    }
    if let Some(start) = start {
        let end = intervals.last().or_abort(500)?.to;
        if micros(start, end) >= duration {
            result.push((start, end, start.checked_add(duration.microseconds())?, true));
        }
    }
    Ok(result)
}

fn cumulative(intervals: &[Interval], duration: i64, window: i64) -> laravel::Result<Vec<Span>> {
    let start = intervals.first().or_abort(500)?.from;
    let end = intervals.last().or_abort(500)?.to;
    let mut knots = BTreeSet::from([start, end]);
    for interval in intervals {
        for point in [interval.from, interval.to] {
            knots.insert(point);
            if let Ok(shifted) = point.checked_add(window.microseconds())
                && shifted < end
            {
                knots.insert(shifted);
            }
        }
    }
    let points: Vec<_> = knots.into_iter().collect();
    let mut prefix = vec![0_i64];
    for interval in intervals {
        let duration = if interval.state == "within_range" {
            0
        } else {
            micros(interval.from, interval.to)
        };
        prefix.push(prefix.last().copied().unwrap_or(0) + duration);
    }
    let mut result = Vec::new();
    let mut active = None;
    for pair in points.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let a = accumulated(intervals, &prefix, left, window);
        let b = accumulated(intervals, &prefix, right, window);
        if active.is_none() && (a >= duration || b >= duration) {
            let threshold = if a >= duration {
                left
            } else {
                left.checked_add((duration - a).microseconds())?
            };
            let evidence_start = threshold
                .checked_sub(window.microseconds())
                .unwrap_or(Timestamp::MIN)
                .max(start);
            active = Some((evidence_start, threshold));
        }
        if let Some((evidence_start, threshold)) = active
            && b < duration
        {
            let finish = left.checked_add(((a - duration).max(0) + 1).microseconds())?;
            result.push((evidence_start, finish, threshold, false));
            active = None;
        }
    }
    if let Some((evidence_start, threshold)) = active {
        result.push((evidence_start, end, threshold, true));
    }
    Ok(result)
}

fn accumulated(intervals: &[Interval], prefix: &[i64], at: Timestamp, window: i64) -> i64 {
    let from = at.checked_sub(window.microseconds()).unwrap_or(Timestamp::MIN);
    integral(intervals, prefix, at) - integral(intervals, prefix, from)
}

fn integral(intervals: &[Interval], prefix: &[i64], at: Timestamp) -> i64 {
    let index = intervals.partition_point(|interval| interval.to <= at);
    prefix[index]
        + intervals
            .get(index)
            .filter(|interval| interval.state != "within_range")
            .map_or(0, |interval| micros(interval.from, at).max(0))
}

fn micros(from: Timestamp, to: Timestamp) -> i64 {
    ((to.as_nanosecond() - from.as_nanosecond()) / 1000) as i64
}
