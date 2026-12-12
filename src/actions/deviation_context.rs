use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{chamber_plans, plan_stages, sensor_coverage};
use crate::models::Sensor;

pub const POLICY: &str = "natural-plan-known-history-v4";

#[derive(Serialize)]
pub struct Context {
    pub policy_version: &'static str,
    pub production_time_basis: &'static str,
    pub sensor_policy: &'static str,
    pub authority: Authority,
    pub streams: BTreeMap<String, Stream>,
    pub unassigned: Vec<Value>,
    pub references: BTreeSet<(&'static str, i64)>,
    pub ongoing: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Authority {
    plan_revision_id: Option<i64>,
    mapping_revision_ids: Vec<i64>,
    movement_revision_ids: Vec<i64>,
    lot_revision_ids: Vec<i64>,
}

#[derive(Serialize)]
pub struct Stream {
    pub lot_id: i64,
    pub metric: String,
    pub rule: Rule,
    pub intervals: Vec<Interval>,
    pub open_at_end: bool,
    pub evidence_references: BTreeSet<(&'static str, i64)>,
}

#[derive(Serialize)]
pub struct Rule {
    pub id: i64,
    pub step_id: i64,
    pub mode: String,
    pub minimum: String,
    pub maximum: String,
    pub duration_microseconds: i64,
    pub window_microseconds: Option<i64>,
}

#[derive(Serialize)]
pub struct Interval {
    pub from: Timestamp,
    pub to: Timestamp,
    pub state: &'static str,
    pub plan_revision_id: i64,
    pub plan_interval_id: i64,
    pub portions: Vec<Portion>,
    pub samples: Vec<Sample>,
}

#[derive(Clone, Serialize, db::FromRow)]
pub struct Portion {
    pub id: i64,
    pub lot_id: i64,
    pub created_on: Date,
    pub lot_code: String,
    pub lot_revision_id: Option<i64>,
    pub starts_on: Date,
    pub ends_on: Option<Date>,
    pub quantity: String,
    pub unit: String,
    pub command_id: i64,
    pub consumed_by: Option<i64>,
    pub origin_revision_id: Option<i64>,
    pub ending_revision_id: Option<i64>,
}

#[derive(Serialize)]
pub struct Sample {
    pub sensor_id: i64,
    pub mapping_revision_id: i64,
    pub mapping_interval_id: i64,
    pub missing_reason: Option<String>,
    pub numeric_value: Option<String>,
    pub unplaced_report_count: i64,
    pub observation: sensor_coverage::Interval,
}

#[derive(db::FromRow)]
struct Mapping {
    id: i64,
    revision_id: i64,
    sensor_id: i64,
    metric: String,
    starts_at: Option<Timestamp>,
    ends_at: Option<Timestamp>,
    certainty: String,
}

struct Coverage {
    intervals: Vec<sensor_coverage::Interval>,
    unplaced_report_count: i64,
    references: BTreeSet<(&'static str, i64)>,
}

async fn coverage(sensor: &Sensor, from: Timestamp, to: Timestamp) -> laravel::Result<Coverage> {
    let mut pending = vec![(from, to)];
    let mut result = Coverage {
        intervals: vec![],
        unplaced_report_count: 0,
        references: BTreeSet::new(),
    };
    while let Some((from, to)) = pending.pop() {
        match sensor_coverage::calculate(sensor, from, to).await {
            Ok(part) => {
                result.unplaced_report_count = result.unplaced_report_count.max(part.unplaced_report_count);
                result.intervals.extend(part.intervals);
                for evidence in part.retained_evidence {
                    result.references.insert(("variant_id", evidence.variant_id));
                    if let Some(id) = evidence.observation_id {
                        result.references.insert(("observation_id", id));
                    }
                }
                for id in part.identity_resolution_ids {
                    result.references.insert(("identity_resolution_id", id));
                }
                for id in part.summary_ids {
                    result.references.insert(("summary_id", id));
                }
            }
            Err(error)
                if error.status().as_u16() == 422 && to.as_nanosecond() - from.as_nanosecond() > 1_000_000_000 =>
            {
                let half = ((to.as_nanosecond() - from.as_nanosecond()) / 2000) as i64;
                let middle = from.checked_add(half.microseconds())?;
                pending.push((middle, to));
                pending.push((from, middle));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(result)
}

pub async fn build(chamber: i64, through: Timestamp) -> laravel::Result<Context> {
    let authority = db::query!("SELECT jsonb_build_object(
        'plan_revision_id',(SELECT id FROM chamber_plan_revisions WHERE chamber_id = {chamber} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1),
        'mapping_revision_ids',COALESCE((SELECT jsonb_agg(r.id ORDER BY r.id) FROM sensors s JOIN LATERAL (
            SELECT id FROM sensor_mapping_revisions WHERE sensor_id = s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            WHERE EXISTS(SELECT 1 FROM sensor_mapping_revisions old JOIN sensor_mapping_intervals i ON i.revision_id = old.id
                WHERE old.sensor_id = s.id AND i.chamber_id = {chamber})),'[]'::jsonb),
        'movement_revision_ids',COALESCE((SELECT jsonb_agg(r.id ORDER BY r.id) FROM (
            SELECT DISTINCT ON(movement_id) id,movement_id FROM movement_revisions ORDER BY movement_id,revision DESC) r
            WHERE EXISTS(SELECT 1 FROM portion_consumptions x JOIN lot_portions p ON p.id = x.portion_id
                WHERE x.command_id = r.movement_id AND EXISTS(SELECT 1 FROM lot_portions touched WHERE touched.lot_id = p.lot_id AND touched.chamber_id = {chamber}))), '[]'::jsonb),
        'lot_revision_ids',COALESCE((SELECT jsonb_agg(l.revision_id ORDER BY l.id) FROM effective_lots l WHERE l.revision_id IS NOT NULL
            AND EXISTS(SELECT 1 FROM lot_portions p WHERE p.lot_id = l.id AND p.chamber_id = {chamber})),'[]'::jsonb))")
        .scalar::<Value>().await?.or_abort(500)?;
    let authority: Authority = serde_json::from_value(authority)?;
    let portions = db::query!(
        "SELECT p.id,p.lot_id,l.created_on,l.code AS lot_code,l.revision_id AS lot_revision_id,p.starts_on,p.ends_on,p.quantity::text AS quantity,l.unit,p.command_id,
            p.consumed_by,p.origin_revision_id,p.ending_revision_id
        FROM effective_portion_stays p JOIN effective_lots l ON l.id = p.lot_id
        JOIN production_commands c ON c.id = p.command_id
        WHERE p.chamber_id = {chamber} AND c.sealed_at IS NOT NULL
        ORDER BY p.lot_id,p.id"
    )
    .select_as::<Portion>()
    .await?;
    let knowledge = db::query!(
        "SELECT h.lot_id,h.command_id,h.gaps FROM lot_history_revisions h
        WHERE EXISTS(SELECT 1 FROM lot_portions p WHERE p.lot_id=h.lot_id AND p.chamber_id={chamber})
        AND h.revision=(SELECT max(revision) FROM lot_history_revisions WHERE lot_id=h.lot_id)"
    )
    .select_as::<HistoryKnowledge>()
    .await?;
    let mappings = db::query!("SELECT i.id,i.revision_id,r.sensor_id,s.metric,i.starts_at,i.ends_at,i.certainty
        FROM sensors s JOIN LATERAL (SELECT id,sensor_id FROM sensor_mapping_revisions WHERE sensor_id = s.id
            AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        JOIN effective_sensor_locations i ON i.revision_id = r.id WHERE i.chamber_id = {chamber} ORDER BY s.id,i.starts_at")
        .select_as::<Mapping>().await?;
    let mut result = Context {
        policy_version: POLICY,
        production_time_basis: "declared-day-midnight-Europe/Madrid",
        sensor_policy: "all-mapped-sensors-required-no-averaging",
        authority,
        streams: BTreeMap::new(),
        unassigned: vec![],
        references: BTreeSet::new(),
        ongoing: false,
    };
    if let Some(id) = result.authority.plan_revision_id {
        result.references.insert(("plan_revision_id", id));
    }
    for id in &result.authority.mapping_revision_ids {
        result.references.insert(("mapping_revision_id", *id));
    }
    for id in &result.authority.movement_revision_ids {
        result.references.insert(("movement_revision_id", *id));
    }
    for id in &result.authority.lot_revision_ids {
        result.references.insert(("lot_revision_id", *id));
    }
    for history in &knowledge {
        result.references.insert(("production_command_id", history.command_id));
    }
    for portion in &portions {
        result.references.insert(("portion_id", portion.id));
        result.references.insert(("production_command_id", portion.command_id));
        if let Some(id) = portion.consumed_by {
            result.references.insert(("production_command_id", id));
        }
        for id in [portion.origin_revision_id, portion.ending_revision_id]
            .into_iter()
            .flatten()
        {
            result.references.insert(("movement_revision_id", id));
        }
    }
    let Some(first_day) = portions.iter().map(|p| p.starts_on).min() else {
        return Ok(result);
    };
    let mut sensors = BTreeMap::new();
    for mapping in &mappings {
        if let Entry::Vacant(entry) = sensors.entry(mapping.sensor_id) {
            entry.insert(Sensor::find_or_fail(mapping.sensor_id).await?);
        }
        result.references.insert(("mapping_revision_id", mapping.revision_id));
    }
    for sensor in sensors.values() {
        if super::reading_windows::mode(sensor.source_id).await?.as_deref() == Some("five_minute") {
            result.policy_version = "natural-plan-five-minute-means-v5";
            result.sensor_policy = "all-mapped-sensors-required-five-minute-means";
            break;
        }
    }
    let mut from = plan_stages::midnight(first_day)?;
    while from < through {
        let day = from.in_tz(plan_stages::TIMEZONE)?.date();
        let next = day.checked_add(1.days())?;
        let assignment = chamber_plans::resolve_at(chamber, None, from).await?;
        let to = plan_stages::midnight(next)?
            .min(through)
            .min(assignment.next_assignment_at.unwrap_or(through));
        let mut present: Vec<_> = portions
            .iter()
            .filter(|p| p.starts_on <= day && p.ends_on.is_none_or(|end| day < end))
            .collect();
        let unknown: Vec<_> = present
            .iter()
            .filter(|p| {
                knowledge.iter().any(|history| {
                    history.lot_id == p.lot_id && history.gaps.iter().any(|gap| gap.from <= day && day < gap.to)
                })
            })
            .copied()
            .collect();
        if !unknown.is_empty() {
            result
                .unassigned
                .push(json!({"from":from,"to":to,"portions":unknown,"reason":"unknown_route"}));
            present.retain(|p| !unknown.iter().any(|other| other.id == p.id));
        }
        if present.is_empty() {
            from = to;
            continue;
        }
        let Some(version) = assignment.plan_version_id else {
            result
                .unassigned
                .push(json!({"from":from,"to":to,"portions":present,"reason":"no_plan"}));
            from = to;
            continue;
        };
        let revision = assignment.revision_id.or_abort(500)?;
        result.references.insert(("plan_revision_id", revision));
        if to == through && present.iter().any(|p| p.ends_on.is_none()) {
            result.ongoing = true;
        }
        let mut coverage = BTreeMap::new();
        for mapping in mappings
            .iter()
            .filter(|m| m.starts_at.is_none_or(|start| start < to) && m.ends_at.is_none_or(|end| from < end))
        {
            if let Entry::Vacant(entry) = coverage.entry(mapping.sensor_id) {
                let samples = self::coverage(&sensors[&mapping.sensor_id], from, to).await?;
                result.references.extend(&samples.references);
                entry.insert(samples);
            }
        }
        let lots: BTreeSet<_> = present.iter().map(|p| p.lot_id).collect();
        for lot in lots {
            let affected: Vec<_> = present
                .iter()
                .filter(|p| p.lot_id == lot)
                .map(|p| (*p).clone())
                .collect();
            let stage = plan_stages::apply(version, affected[0].created_on, day).await?;
            let step = stage.definition["id"].as_i64().or_abort(500)?;
            result.references.insert(("step_id", step));
            let rules = stage.definition["rules"].as_array().or_abort(500)?;
            for definition in rules {
                let metric = definition["metric"].as_str().or_abort(500)?;
                let rule = rule(step, &stage.definition, definition)?;
                result.references.insert(("rule_id", rule.id));
                let scope = format!("measured:{chamber}:{lot}:{}", rule.id);
                let stream = result.streams.entry(scope).or_insert_with(|| Stream {
                    lot_id: lot,
                    metric: metric.into(),
                    rule,
                    intervals: vec![],
                    open_at_end: false,
                    evidence_references: BTreeSet::new(),
                });
                let selected: Vec<_> = mappings
                    .iter()
                    .filter(|m| {
                        m.metric == metric
                            && m.starts_at.is_none_or(|start| start < to)
                            && m.ends_at.is_none_or(|end| from < end)
                    })
                    .collect();
                let mut boundaries = BTreeSet::from([from, to]);
                for mapping in &selected {
                    stream
                        .evidence_references
                        .extend(&coverage[&mapping.sensor_id].references);
                    boundaries.insert(mapping.starts_at.unwrap_or(from).max(from));
                    boundaries.insert(mapping.ends_at.unwrap_or(to).min(to));
                    for interval in &coverage[&mapping.sensor_id].intervals {
                        boundaries.insert(interval.from);
                        boundaries.insert(interval.to);
                    }
                }
                let boundaries: Vec<_> = boundaries.into_iter().collect();
                let minimum: Decimal = stream.rule.minimum.parse()?;
                let maximum: Decimal = stream.rule.maximum.parse()?;
                for pair in boundaries.windows(2) {
                    let (start, end) = (pair[0], pair[1]);
                    let mut samples = Vec::new();
                    let mut missing = false;
                    let mut measured = false;
                    for mapping in selected
                        .iter()
                        .filter(|m| m.starts_at.is_none_or(|at| at <= start) && m.ends_at.is_none_or(|end| start < end))
                    {
                        let source = &coverage[&mapping.sensor_id];
                        let index = source.intervals.partition_point(|i| i.to <= start);
                        let observation = source.intervals.get(index).or_abort(500)?.clone();
                        let reason = if mapping.certainty == "uncertain" {
                            Some("uncertain_mapping")
                        } else if observation
                            .observed_at
                            .zip(mapping.starts_at)
                            .is_some_and(|(at, start)| at < start)
                        {
                            Some("reading_before_mapping")
                        } else {
                            observation.reason
                        };
                        let numeric_value = if reason.is_none() {
                            observation.numeric_value.clone()
                        } else {
                            None
                        };
                        missing |= numeric_value.is_none();
                        if let Some(value) = &numeric_value {
                            let value: Decimal = value.parse()?;
                            measured |= value < minimum || value > maximum;
                        }
                        for evidence in &observation.evidence {
                            result.references.insert(("variant_id", evidence.variant_id));
                            if let Some(id) = evidence.observation_id {
                                result.references.insert(("observation_id", id));
                            }
                        }
                        samples.push(Sample {
                            sensor_id: mapping.sensor_id,
                            mapping_revision_id: mapping.revision_id,
                            mapping_interval_id: mapping.id,
                            missing_reason: reason.map(str::to_owned),
                            numeric_value,
                            unplaced_report_count: source.unplaced_report_count,
                            observation,
                        });
                    }
                    missing |= samples.is_empty();
                    let state = if measured {
                        "measured_outside"
                    } else if missing {
                        "missing_assumed_outside"
                    } else {
                        "within_range"
                    };
                    stream.intervals.push(Interval {
                        from: start,
                        to: end,
                        state,
                        plan_revision_id: revision,
                        plan_interval_id: assignment.interval_id.or_abort(500)?,
                        portions: affected.clone(),
                        samples,
                    });
                }
            }
        }
        from = to;
    }
    let on = through.in_tz(plan_stages::TIMEZONE)?.date();
    let present: Vec<_> = portions
        .iter()
        .filter(|p| p.starts_on <= on && p.ends_on.is_none_or(|end| on < end))
        .collect();
    result.ongoing = !present.is_empty();
    let assignment = chamber_plans::resolve_at(chamber, None, through).await?;
    if let Some(version) = assignment.plan_version_id {
        for lot in present.iter().map(|p| p.lot_id).collect::<BTreeSet<_>>() {
            let origin = present.iter().find(|p| p.lot_id == lot).or_abort(500)?.created_on;
            let stage = plan_stages::apply(version, origin, on).await?;
            for definition in stage.definition["rules"].as_array().or_abort(500)? {
                let id = definition["id"].as_i64().or_abort(500)?;
                if let Some(stream) = result.streams.get_mut(&format!("measured:{chamber}:{lot}:{id}")) {
                    stream.open_at_end = true;
                }
            }
        }
    }
    Ok(result)
}

#[derive(db::FromRow)]
struct HistoryKnowledge {
    lot_id: i64,
    command_id: i64,
    #[db(json)]
    gaps: Vec<super::lot_registrations::Gap>,
}

fn rule(step: i64, stage: &Value, rule: &Value) -> laravel::Result<Rule> {
    let metric = rule["metric"].as_str().or_abort(500)?;
    let number = |value: &Value| -> laravel::Result<Decimal> { Ok(value.as_str().or_abort(500)?.parse()?) };
    Ok(Rule {
        id: rule["id"].as_i64().or_abort(500)?,
        step_id: step,
        mode: rule["mode"].as_str().or_abort(500)?.into(),
        minimum: (number(&stage[format!("{metric}_min")])? - number(&rule["permitted_below"])?).to_string(),
        maximum: (number(&stage[format!("{metric}_max")])? + number(&rule["permitted_above"])?).to_string(),
        duration_microseconds: hours(&rule["duration_hours"])?,
        window_microseconds: if rule["window_hours"].is_null() {
            None
        } else {
            Some(hours(&rule["window_hours"])?)
        },
    })
}

fn hours(value: &Value) -> laravel::Result<i64> {
    let value: Decimal = value.as_str().or_abort(500)?.parse()?;
    let micros = value * Decimal::from(3_600_000_000_i64);
    match micros.to_i64() {
        Some(value) if value > 0 && micros.is_integer() => Ok(value),
        _ => Err(laravel::abort(422)),
    }
}
