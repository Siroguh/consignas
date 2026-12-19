use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    chamber_plans,
    conditions::{self, State},
    plan_stages, sensor_coverage,
};
use crate::models::Sensor;

pub const POLICY: &str = "natural-plan-five-minute-unknown-v6";

#[derive(Serialize)]
pub struct Context {
    pub policy_version: &'static str,
    pub production_time_basis: &'static str,
    pub sensor_policy: &'static str,
    pub authority: Authority,
    pub streams: BTreeMap<String, Stream>,
    pub unassigned: Vec<Value>,
    pub ongoing: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Authority {
    plan_revision_id: Option<i64>,
    mapping_revision_ids: Vec<i64>,
    movement_revision_ids: Vec<i64>,
    #[serde(skip_serializing)]
    movements_by_lot: BTreeMap<i64, Vec<i64>>,
    lot_revision_ids: Vec<i64>,
}

impl Authority {
    pub fn for_episode(&self, stream: &Stream, from: Timestamp, to: Timestamp) -> Value {
        let start = stream.intervals.partition_point(|i| i.to <= from);
        let mut mappings = BTreeSet::new();
        let mut lots = BTreeSet::new();
        for interval in stream.intervals[start..].iter().take_while(|i| i.from < to) {
            mappings.extend(interval.samples.iter().map(|s| s.mapping_revision_id));
            lots.extend(interval.portions.iter().filter_map(|p| p.lot_revision_id));
        }
        json!({"plan_version_id":stream.plan_version_id,"mapping_revision_ids":mappings,
            "movement_revision_ids":self.movements_by_lot.get(&stream.lot_id).map(Vec::as_slice).unwrap_or_default(),
            "lot_revision_ids":lots})
    }
}

#[derive(Serialize)]
pub struct Stream {
    pub lot_id: i64,
    pub plan_version_id: i64,
    pub metric: String,
    pub rule: Rule,
    pub intervals: Vec<Interval>,
    pub open_at_end: bool,
}

#[derive(Serialize)]
pub struct Rule {
    pub response: super::alert_rules::Response,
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
    pub state: State,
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

pub async fn build(chamber: i64, through: Timestamp) -> laravel::Result<Context> {
    period(chamber, None, through).await
}

pub async fn period(chamber: i64, since: Option<Timestamp>, through: Timestamp) -> laravel::Result<Context> {
    let through = through.min(conditions::closed_at(laravel::now().timestamp())?);
    let authority = db::query!("WITH movements AS (
            SELECT DISTINCT p.lot_id,r.id FROM portion_consumptions x JOIN lot_portions p ON p.id=x.portion_id
            JOIN LATERAL (SELECT id FROM movement_revisions WHERE movement_id=x.command_id ORDER BY revision DESC LIMIT 1) r ON true
            WHERE EXISTS(SELECT 1 FROM lot_portions touched WHERE touched.lot_id=p.lot_id AND touched.chamber_id={chamber})
        ) SELECT jsonb_build_object(
        'plan_revision_id',(SELECT id FROM chamber_plan_revisions WHERE chamber_id = {chamber} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1),
        'mapping_revision_ids',COALESCE((SELECT jsonb_agg(r.id ORDER BY r.id) FROM sensors s JOIN LATERAL (
            SELECT id FROM sensor_mapping_revisions WHERE sensor_id = s.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            WHERE EXISTS(SELECT 1 FROM sensor_mapping_revisions old JOIN sensor_mapping_intervals i ON i.revision_id = old.id
                WHERE old.sensor_id = s.id AND i.chamber_id = {chamber})),'[]'::jsonb),
        'movement_revision_ids',COALESCE((SELECT jsonb_agg(DISTINCT id ORDER BY id) FROM movements),'[]'::jsonb),
        'movements_by_lot',COALESCE((SELECT jsonb_object_agg(lot_id,ids) FROM (
            SELECT lot_id,jsonb_agg(id ORDER BY id) ids FROM movements GROUP BY lot_id) m),'{{}}'::jsonb),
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
        "SELECT h.lot_id,h.gaps FROM lot_history_revisions h
        WHERE EXISTS(SELECT 1 FROM lot_portions p WHERE p.lot_id=h.lot_id AND p.chamber_id={chamber})
        AND h.revision=(SELECT max(revision) FROM lot_history_revisions WHERE lot_id=h.lot_id)"
    )
    .select_as::<HistoryKnowledge>()
    .await?;
    let mappings = db::query!("SELECT i.id,i.revision_id,r.sensor_id,s.metric,i.starts_at,i.ends_at,i.certainty
        FROM sensors s JOIN LATERAL (SELECT id,sensor_id FROM sensor_mapping_revisions WHERE sensor_id = s.id
            AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        JOIN sensor_mapping_intervals i ON i.revision_id = r.id WHERE i.chamber_id = {chamber} ORDER BY s.id,i.starts_at")
        .select_as::<Mapping>().await?;
    let mut result = Context {
        policy_version: POLICY,
        production_time_basis: "declared-day-midnight-Europe/Madrid",
        sensor_policy: "all-mapped-sensors-required-five-minute-means",
        authority,
        streams: BTreeMap::new(),
        unassigned: vec![],
        ongoing: false,
    };
    let Some(first_day) = portions.iter().map(|p| p.starts_on).min() else {
        return Ok(result);
    };
    let mut sensors = BTreeMap::new();
    for mapping in &mappings {
        if let Entry::Vacant(entry) = sensors.entry(mapping.sensor_id) {
            entry.insert(Sensor::find_or_fail(mapping.sensor_id).await?);
        }
    }
    let mut from = plan_stages::midnight(first_day)?;
    if let Some(start) = since {
        from = from.max(start);
    }
    while from < through {
        let day = from.in_tz(plan_stages::TIMEZONE)?.date();
        if !portions
            .iter()
            .any(|p| p.starts_on <= day && p.ends_on.is_none_or(|end| day < end))
        {
            let Some(next) = portions.iter().map(|p| p.starts_on).filter(|date| *date > day).min() else {
                break;
            };
            from = plan_stages::midnight(next)?;
            continue;
        }
        let next = day.checked_add(1.days())?;
        let assignment = chamber_plans::resolve_at(chamber, from).await?;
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
        let mut coverage = BTreeMap::new();
        for mapping in mappings
            .iter()
            .filter(|m| m.starts_at.is_none_or(|start| start < to) && m.ends_at.is_none_or(|end| from < end))
        {
            if let Entry::Vacant(entry) = coverage.entry(mapping.sensor_id) {
                let samples = sensor_coverage::calculate(&sensors[&mapping.sensor_id], from, to).await?;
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
            let rules = stage.definition["rules"].as_array().or_abort(500)?;
            for definition in rules {
                let metric = definition["metric"].as_str().or_abort(500)?;
                let rule = rule(step, &stage.definition, definition)?;
                let scope = format!("measured:{chamber}:{lot}:{}", rule.id);
                let stream = result.streams.entry(scope).or_insert_with(|| Stream {
                    lot_id: lot,
                    plan_version_id: version,
                    metric: metric.into(),
                    rule,
                    intervals: vec![],
                    open_at_end: false,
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
                    let mut states = Vec::new();
                    for mapping in selected
                        .iter()
                        .filter(|m| m.starts_at.is_none_or(|at| at <= start) && m.ends_at.is_none_or(|end| start < end))
                    {
                        let source = &coverage[&mapping.sensor_id];
                        let index = source.intervals.partition_point(|i| i.to <= start);
                        let observation = source.intervals.get(index).or_abort(500)?.clone();
                        let reason = if mapping.certainty == "uncertain" {
                            Some("uncertain_mapping")
                        } else if mapping.starts_at.is_some_and(|at| observation.from < at)
                            || mapping.ends_at.is_some_and(|at| at < observation.to)
                        {
                            Some("partial_mapping_window")
                        } else {
                            observation.reason
                        };
                        let numeric_value = if reason.is_none() {
                            observation.numeric_value.clone()
                        } else {
                            None
                        };
                        let value = numeric_value.as_deref().map(str::parse::<Decimal>).transpose()?;
                        states.push(State::classify(value.as_ref(), &minimum, &maximum));
                        samples.push(Sample {
                            sensor_id: mapping.sensor_id,
                            mapping_revision_id: mapping.revision_id,
                            mapping_interval_id: mapping.id,
                            missing_reason: reason.map(str::to_owned),
                            numeric_value,
                            observation,
                        });
                    }
                    let state = State::required(states.into_iter());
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
    result.ongoing = !present.is_empty() || portions.iter().any(|p| p.starts_on > on);
    let present: Vec<_> = present
        .into_iter()
        .filter(|p| {
            !knowledge.iter().any(|history| {
                history.lot_id == p.lot_id && history.gaps.iter().any(|gap| gap.from <= on && on < gap.to)
            })
        })
        .collect();
    let assignment = chamber_plans::resolve_at(chamber, through).await?;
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
    #[db(json)]
    gaps: Vec<super::lot_registrations::Gap>,
}

fn rule(step: i64, stage: &Value, rule: &Value) -> laravel::Result<Rule> {
    let metric = rule["metric"].as_str().or_abort(500)?;
    let number = |value: &Value| -> laravel::Result<Decimal> { Ok(value.as_str().or_abort(500)?.parse()?) };
    Ok(Rule {
        response: serde_json::from_value::<Option<super::alert_rules::Response>>(rule["response"].clone())?
            .unwrap_or_default(),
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
