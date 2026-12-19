use laravel::{numeric::Decimal, prelude::*, time::Timestamp};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    WithinRange,
    MeasuredOutside,
    Unknown,
}

impl State {
    pub fn classify(value: Option<&Decimal>, minimum: &Decimal, maximum: &Decimal) -> Self {
        match value {
            None => Self::Unknown,
            Some(v) if v < minimum || v > maximum => Self::MeasuredOutside,
            Some(_) => Self::WithinRange,
        }
    }

    pub fn required(states: impl Iterator<Item = Self>) -> Self {
        let mut combined = None;
        for state in states {
            match state {
                Self::MeasuredOutside => return state,
                Self::Unknown => combined = Some(state),
                Self::WithinRange => {
                    combined.get_or_insert(state);
                }
            }
        }
        combined.unwrap_or(Self::Unknown)
    }
}

#[derive(Clone, Copy, Serialize)]
pub struct Interval {
    pub from: Timestamp,
    pub to: Timestamp,
    pub state: State,
}

pub fn closed_at(at: Timestamp) -> laravel::Result<Timestamp> {
    Ok(Timestamp::from_second(at.as_second().div_euclid(300) * 300)?)
}

pub fn micros(from: Timestamp, to: Timestamp) -> i64 {
    ((to.as_nanosecond() - from.as_nanosecond()) / 1000) as i64
}

#[derive(Debug, Serialize)]
pub struct Span {
    #[serde(skip)]
    pub replay_from: Timestamp,
    pub from: Timestamp,
    pub to: Timestamp,
    pub threshold_at: Timestamp,
    pub continuing: bool,
    pub measured_microseconds: i64,
    pub unknown_microseconds: i64,
}

#[derive(Debug, Serialize)]
pub struct Evaluation {
    pub confirmed: Vec<Span>,
    pub uncertain: Vec<Span>,
}

pub fn evaluate(intervals: &[Interval], duration: i64, window: Option<i64>) -> laravel::Result<Evaluation> {
    with_recovery(intervals, duration, window, 0)
}

pub fn with_recovery(
    intervals: &[Interval],
    duration: i64,
    window: Option<i64>,
    recovery: i64,
) -> laravel::Result<Evaluation> {
    let lower = crossings(intervals, duration, window, false)?;
    let mut confirmed = vec![];
    let mut uncertain = vec![];
    let mut possible: Vec<Span> = vec![];
    for mut span in crossings(intervals, duration, window, true)? {
        if recovery > 0 && !span.continuing {
            let first = intervals.partition_point(|v| v.to <= span.to);
            let mut clear_since = span.to;
            let mut cursor = span.to;
            for v in &intervals[first..] {
                if v.from > cursor {
                    break;
                }
                cursor = v.to;
                if v.state != State::WithinRange {
                    clear_since = cursor;
                }
                if micros(clear_since, cursor) >= recovery {
                    cursor = clear_since.checked_add(recovery.microseconds())?;
                    break;
                }
            }
            span.continuing =
                micros(clear_since, cursor) < recovery && intervals.last().is_some_and(|v| v.to == cursor);
            span.to = cursor;
        }
        if let Some(previous) = possible.last_mut()
            && span.threshold_at <= previous.to
        {
            if span.to >= previous.to {
                previous.to = span.to;
                previous.continuing = span.continuing;
            }
        } else {
            possible.push(span);
        }
    }
    for mut upper in possible {
        let first = intervals.partition_point(|v| v.to <= upper.from);
        let Some(observation) = intervals[first..]
            .iter()
            .take_while(|v| v.from < upper.to)
            .find(|v| v.state == State::MeasuredOutside)
        else {
            continue;
        };
        // A correction can remove the proof but leave an earlier possible exposure.
        upper.replay_from = upper.from.max(
            observation
                .from
                .checked_sub(window.unwrap_or(duration).microseconds())
                .unwrap_or(Timestamp::MIN),
        );
        let i = lower.partition_point(|s| s.threshold_at < upper.threshold_at);
        let proof = lower.get(i).filter(|s| s.threshold_at <= upper.to);
        // After confirmation a gap alone cannot prove recovery.
        if let Some(proof) = proof {
            upper.from = proof.from;
            upper.threshold_at = proof.threshold_at;
        } else {
            // A long silence cannot date a warning before the first adverse observation.
            upper.threshold_at = upper.threshold_at.max(observation.from);
            upper.from = upper.from.max(
                upper
                    .threshold_at
                    .checked_sub(window.unwrap_or(duration).microseconds())
                    .unwrap_or(Timestamp::MIN),
            );
        }
        let first = intervals.partition_point(|v| v.to <= upper.from);
        upper.measured_microseconds = 0;
        upper.unknown_microseconds = 0;
        for v in intervals[first..].iter().take_while(|v| v.from < upper.to) {
            let elapsed = micros(v.from.max(upper.from), v.to.min(upper.to));
            match v.state {
                State::MeasuredOutside => upper.measured_microseconds += elapsed,
                State::Unknown => upper.unknown_microseconds += elapsed,
                State::WithinRange => (),
            }
        }
        if proof.is_some() {
            confirmed.push(upper);
        } else {
            uncertain.push(upper);
        }
    }
    Ok(Evaluation { confirmed, uncertain })
}

fn crossings(
    intervals: &[Interval],
    duration: i64,
    window: Option<i64>,
    include_unknown: bool,
) -> laravel::Result<Vec<Span>> {
    let mut spans = Vec::new();
    let mut remaining = intervals;
    while !remaining.is_empty() {
        let n = remaining
            .windows(2)
            .position(|w| w[0].to != w[1].from)
            .map_or(remaining.len(), |i| i + 1);
        let (series, rest) = remaining.split_at(n);
        remaining = rest;
        let mut totals = vec![(0, 0)];
        for interval in series {
            let (mut measured, mut unknown) = *totals.last().unwrap();
            let elapsed = micros(interval.from, interval.to);
            match interval.state {
                State::MeasuredOutside => measured += elapsed,
                State::Unknown => unknown += elapsed,
                State::WithinRange => (),
            }
            totals.push((measured, unknown));
        }
        let integral = |at: Timestamp| {
            let i = series.partition_point(|v| v.to <= at);
            let (mut measured, mut unknown) = totals[i];
            if let Some(v) = series.get(i) {
                let part = micros(v.from, at).max(0);
                match v.state {
                    State::MeasuredOutside => measured += part,
                    State::Unknown => unknown += part,
                    State::WithinRange => (),
                }
            }
            (measured, unknown)
        };
        let mut record = |from, to, threshold_at, continuing| {
            let (a, b) = integral(from);
            let (c, d) = integral(to);
            if c > a {
                spans.push(Span {
                    replay_from: from,
                    from,
                    to,
                    threshold_at,
                    continuing,
                    measured_microseconds: c - a,
                    unknown_microseconds: d - b,
                });
            }
        };
        if let Some(window) = window {
            cumulative(
                series,
                duration,
                window,
                |at| {
                    let (measured, unknown) = integral(at);
                    if include_unknown { measured + unknown } else { measured }
                },
                record,
            )?;
        } else {
            let counts =
                |v: &Interval| v.state == State::MeasuredOutside || (include_unknown && v.state == State::Unknown);
            for group in series.chunk_by(|a, b| counts(a) == counts(b)) {
                let from = group[0].from;
                let to = group.last().unwrap().to;
                if counts(&group[0]) && micros(from, to) >= duration {
                    record(
                        from,
                        to,
                        from.checked_add(duration.microseconds())?,
                        to == series.last().unwrap().to,
                    );
                }
            }
        }
    }
    Ok(spans)
}

fn cumulative(
    series: &[Interval],
    duration: i64,
    window: i64,
    integral: impl Fn(Timestamp) -> i64,
    mut record: impl FnMut(Timestamp, Timestamp, Timestamp, bool),
) -> laravel::Result<()> {
    let start = series[0].from;
    let end = series.last().unwrap().to;
    let mut points = vec![end];
    for v in series {
        points.push(v.from);
        if let Ok(shifted) = v.from.checked_add(window.microseconds())
            && shifted < end
        {
            points.push(shifted);
        }
    }
    points.sort_unstable();
    points.dedup();
    let since = |at: Timestamp| {
        at.checked_sub(window.microseconds())
            .unwrap_or(Timestamp::MIN)
            .max(start)
    };
    let total = |at| integral(at) - integral(since(at));
    let mut active = None;
    // Both ends of the moving window have constant slope between these boundaries.
    for pair in points.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let (a, b) = (total(left), total(right));
        if active.is_none() && b >= duration {
            active = Some(left.checked_add((duration - a).max(0).microseconds())?);
        }
        if b < duration
            && let Some(threshold) = active.take()
        {
            record(
                since(threshold),
                left.checked_add((a - duration + 1).microseconds())?,
                threshold,
                false,
            );
        }
    }
    if let Some(threshold) = active {
        record(since(threshold), end, threshold, true);
    }
    Ok(())
}
