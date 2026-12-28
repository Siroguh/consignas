use std::collections::BTreeMap;

use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde_json::Value;

use super::incidents::{self, Finding, Snapshot};

type Findings = BTreeMap<String, Vec<Finding>>;

// The participants and their plan steps belong to the snapshot, even after a portion is consumed.
async fn events(chamber: i64, history: Option<i64>) -> laravel::Result<Vec<Event>> {
    db::query!("SELECT h.id,h.effective_on,h.effective_at,h.snapshot,
        COALESCE((SELECT jsonb_agg(jsonb_build_object('lot_id',p.lot_id,'id',part.id,'step_id',p.step_id,
            'natural',jsonb_build_object('temperature_min',s.temperature_min::text,'temperature_max',s.temperature_max::text,
                'humidity_min',s.humidity_min::text,'humidity_max',s.humidity_max::text)) ORDER BY p.lot_id,part.id)
            FROM jsonb_to_recordset(h.snapshot->'participants') p(lot_id bigint,step_id bigint,portion_ids jsonb)
            CROSS JOIN LATERAL jsonb_array_elements_text(p.portion_ids) a
            JOIN lot_portions part ON part.id=a.value::bigint AND part.lot_id=p.lot_id
            JOIN plan_steps s ON s.id=p.step_id AND s.version_id=(h.snapshot->>'plan_version_id')::bigint),'[]'::jsonb) AS portions
        FROM effective_setpoint_history h WHERE h.chamber_id={chamber} AND ({history}::bigint IS NULL OR h.id={history})
        ORDER BY h.effective_at,h.revision").select_as().await
}

fn findings(chamber: i64, event: &Event) -> laravel::Result<Findings> {
    let state = &event.snapshot;
    let mut desired = Findings::new();
    if state["mode"] == "fixed" {
        return Ok(desired);
    }
    let Some(version) = state["plan_version_id"]
        .as_i64()
        .filter(|_| state["applied"].is_object())
    else {
        return Ok(desired);
    };
    let manual = state["active_manual_id"].as_i64();
    let manual_changes_plan = manual.is_some()
        && (outside(&state["applied"], &state["nominal"])? || outside(&state["nominal"], &state["applied"])?);
    for portion in &event.portions {
        if outside(&state["applied"], &portion.natural)? {
            let scope = if manual_changes_plan {
                format!("manual:{}", manual.or_abort(500)?)
            } else {
                format!("mismatch:{chamber}:{}", portion.lot_id)
            };
            desired.entry(scope).or_default().push(Finding {
                lot_id: portion.lot_id,
                portion_id: portion.id,
                plan_version_id: version,
                step_id: portion.step_id,
                setpoint_history_id: event.id,
                expected_limits: portion.natural.clone(),
                applied_limits: state["applied"].clone(),
            });
        }
    }
    Ok(desired)
}

pub async fn sync(chamber: i64, history: i64, actor: i64, command: Option<i64>) -> laravel::Result<()> {
    let event = events(chamber, Some(history)).await?.pop().or_abort(500)?;
    let state = &event.snapshot;
    let on = event.effective_on;
    let desired = findings(chamber, &event)?;
    let manual = state["active_manual_id"].as_i64();
    let active = db::query!("SELECT i.id, i.scope_key, i.manual_id FROM incidents i
        JOIN LATERAL (SELECT fact_status FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        WHERE i.chamber_id = {chamber} AND i.category IN ('manual_setpoint','setpoint_mismatch') AND r.fact_status IN ('active','unknown') ORDER BY i.id")
        .select_as::<Active>().await?;
    for existing in active {
        if desired.contains_key(&existing.scope_key) {
            continue;
        }
        incidents::lock(existing.id).await?;
        let mut snapshot = incidents::latest(existing.id).await?.or_abort(500)?.snapshot;
        let ended = if let Some(manual) = existing.manual_id {
            db::query!("SELECT effective_on FROM effective_manual_endings WHERE manual_id = {manual}")
                .scalar::<Date>()
                .await?
                .unwrap_or(on)
        } else {
            on
        };
        let unknown = existing.manual_id.is_none() && state["mode"] == "unassigned";
        snapshot.fact_status = if unknown { "unknown" } else { "ended" }.into();
        snapshot.ended_on = if unknown {
            None
        } else {
            Some(ended.max(snapshot.occurred_on))
        };
        snapshot.setpoint_history_id = Some(history);
        incidents::append(existing.id, actor, command, &snapshot).await?;
    }
    for (scope, findings) in desired {
        let is_manual = scope.starts_with("manual:");
        let manual_id = if is_manual { manual } else { None };
        let existing = db::query!("SELECT i.id FROM incidents i
            JOIN LATERAL (SELECT fact_status FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            WHERE i.scope_key = {scope} AND (r.fact_status IN ('active','unknown') OR i.manual_id IS NOT NULL) ORDER BY i.id DESC LIMIT 1")
            .scalar::<i64>().await?;
        let id = match existing {
            Some(id) => {
                incidents::lock(id).await?;
                id
            }
            None => create(chamber, actor, &scope, manual_id, &format!("{scope}:{history}")).await?,
        };
        let previous = incidents::latest(id).await?;
        let mut snapshot = evidence(is_manual, history, on, findings);
        if let Some(previous) = previous {
            snapshot.occurred_on = previous.snapshot.occurred_on;
            snapshot.status = previous.snapshot.status;
        }
        incidents::append(id, actor, command, &snapshot).await?;
    }
    Ok(())
}

async fn create(
    chamber: i64,
    actor: i64,
    scope: &str,
    manual_id: Option<i64>,
    detection: &str,
) -> laravel::Result<i64> {
    let category = if manual_id.is_some() {
        "manual_setpoint"
    } else {
        "setpoint_mismatch"
    };
    let now = laravel::now();
    db::query!(
        "INSERT INTO incidents(category,origin,chamber_id,manual_id,detection_key,scope_key,actor_id,recorded_at)
        VALUES ({category},'automatic',{chamber},{manual_id},{detection},{scope},{actor},{now}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .or_abort(500)
}

fn evidence(is_manual: bool, history: i64, on: Date, findings: Vec<Finding>) -> Snapshot {
    let mut lots: Vec<_> = findings.iter().map(|finding| finding.lot_id).collect();
    lots.sort();
    lots.dedup();
    let title = if is_manual {
        "Consigna manual fuera de plan"
    } else {
        "Consigna incompatible con la edad del lote"
    };
    let description = if is_manual {
        "La consigna manual aplicada queda fuera del rango previsto por el plan para los lotes indicados. Se conservan las consignas previstas, las aplicadas y las porciones afectadas."
    } else {
        "La consigna registrada en la cámara queda fuera del rango previsto por la edad de este lote."
    };
    Snapshot {
        title: title.into(),
        description: description.into(),
        occurred_on: on,
        status: "open".into(),
        fact_status: "active".into(),
        ended_on: None,
        setpoint_history_id: Some(history),
        lot_ids: lots,
        findings,
    }
}

#[derive(db::FromRow)]
struct Event {
    id: i64,
    effective_on: Date,
    effective_at: Timestamp,
    #[db(json)]
    portions: Vec<Portion>,
    #[db(json)]
    snapshot: Value,
}

struct Episode {
    scope: String,
    manual: Option<i64>,
    starts_at: Timestamp,
    ends_at: Option<Timestamp>,
    revisions: Vec<Snapshot>,
}

#[derive(db::FromRow)]
struct Existing {
    id: i64,
    scope_key: String,
    starts_at: Timestamp,
    ends_at: Option<Timestamp>,
    deleted: bool,
    #[db(json)]
    evidence: Vec<i64>,
}

fn episodes(chamber: i64, history: Vec<Event>) -> laravel::Result<Vec<Episode>> {
    let mut episodes: Vec<Episode> = Vec::new();
    let mut open = BTreeMap::<String, usize>::new();
    for event in history {
        let desired = findings(chamber, &event)?;
        for (scope, index) in open.clone() {
            if desired.contains_key(&scope) {
                continue;
            }
            let episode = &mut episodes[index];
            let mut last = episode.revisions.last().or_abort(500)?.clone();
            if last.fact_status == "ended" {
                if event.snapshot["active_manual_id"].as_i64() != episode.manual {
                    open.remove(&scope);
                }
                continue;
            }
            let unknown = episode.manual.is_none() && event.snapshot["mode"] == "unassigned";
            last.fact_status = if unknown { "unknown" } else { "ended" }.into();
            last.ended_on = (!unknown).then_some(event.effective_on);
            episode.ends_at = (!unknown).then_some(event.effective_at);
            last.setpoint_history_id = Some(event.id);
            episode.revisions.push(last);
            if !unknown && episode.manual.is_none() {
                open.remove(&scope);
            }
            if episode.manual.is_some() && event.snapshot["active_manual_id"].as_i64() != episode.manual {
                open.remove(&scope);
            }
        }
        for (scope, items) in desired {
            let manual = event.snapshot["active_manual_id"]
                .as_i64()
                .filter(|_| scope.starts_with("manual:"));
            let index = *open.entry(scope.clone()).or_insert_with(|| {
                episodes.push(Episode {
                    scope,
                    manual,
                    starts_at: event.effective_at,
                    ends_at: None,
                    revisions: vec![],
                });
                episodes.len() - 1
            });
            episodes[index].ends_at = None;
            let revisions = &mut episodes[index].revisions;
            let on = revisions.first().map_or(event.effective_on, |s| s.occurred_on);
            revisions.push(evidence(manual.is_some(), event.id, on, items));
        }
    }
    Ok(episodes)
}

impl Existing {
    fn overlaps(&self, episode: &Episode) -> bool {
        self.scope_key == episode.scope
            && (episode.manual.is_some()
                || (self.ends_at.is_none_or(|end| episode.starts_at < end)
                    && episode.ends_at.is_none_or(|end| self.starts_at < end))
                || episode.revisions.iter().any(|r| {
                    r.fact_status == "active" && r.setpoint_history_id.is_some_and(|id| self.evidence.contains(&id))
                }))
    }
}

pub(super) async fn reconcile(chamber: i64, actor: i64, command: i64) -> laravel::Result<()> {
    let episodes = episodes(chamber, events(chamber, None).await?)?;
    let existing=db::query!("SELECT i.id,i.scope_key,f.starts_at,f.evidence,
        CASE WHEN r.fact_status='ended' THEN last_event.effective_at END AS ends_at,
        EXISTS(SELECT 1 FROM incident_deletions WHERE incident_id=i.id) AS deleted
        FROM incidents i JOIN LATERAL (SELECT fact_status,setpoint_history_id FROM incident_revisions WHERE incident_id=i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        JOIN chamber_setpoint_history last_event ON last_event.id=r.setpoint_history_id
        JOIN LATERAL (SELECT min(h.effective_at) AS starts_at,jsonb_agg(DISTINCT h.id) AS evidence
            FROM incident_revisions v JOIN chamber_setpoint_history h ON h.id=v.setpoint_history_id
            LEFT JOIN setpoint_supersessions x ON x.history_id=h.id
            WHERE v.incident_id=i.id AND v.fact_status='active' AND (x.command_id IS NULL OR x.command_id={command})) f ON f.starts_at IS NOT NULL
        WHERE i.chamber_id={chamber} AND i.category IN ('manual_setpoint','setpoint_mismatch') AND r.fact_status<>'superseded'
        ORDER BY i.id FOR UPDATE OF i").select_as::<Existing>().await?;
    let mut degrees = vec![0; existing.len()];
    let matches: Vec<Vec<_>> = episodes
        .iter()
        .map(|episode| {
            existing
                .iter()
                .enumerate()
                .filter_map(|(i, old)| {
                    if !old.overlaps(episode) {
                        return None;
                    }
                    degrees[i] += 1;
                    Some(i)
                })
                .collect()
        })
        .collect();
    let mut reused = vec![false; existing.len()];
    for (episode, indices) in episodes.into_iter().zip(matches) {
        let first = episode.revisions.first().or_abort(500)?;
        // A hidden episode must remain attached to its evidence even when a correction splits it.
        let prior = if let Some(index) = indices.first()
            && ((indices.len() == 1 && degrees[*index] == 1) || indices.iter().all(|i| existing[*i].deleted))
        {
            reused[*index] = true;
            Some(&existing[*index])
        } else {
            None
        };
        let id = if let Some(old) = prior {
            old.id
        } else {
            let detection = format!(
                "{}:{}:{command}",
                episode.scope,
                first.setpoint_history_id.or_abort(500)?
            );
            let id = create(chamber, actor, &episode.scope, episode.manual, &detection).await?;
            let relation = if indices.len() > 1 { "merged" } else { "split" };
            for index in &indices {
                let old = existing[*index].id;
                db::query!("INSERT INTO deviation_incident_links(previous_incident_id,next_incident_id,relation) VALUES ({old},{id},{relation})").insert().await?;
            }
            id
        };
        let previous = incidents::latest(id).await?;
        let last = episode.revisions.last().or_abort(500)?;
        let changed_evidence = |s: &Snapshot| {
            s.fact_status == "active"
                && s.setpoint_history_id
                    .is_some_and(|h| prior.is_none_or(|old| !old.evidence.contains(&h)))
        };
        if !episode.revisions.iter().any(changed_evidence)
            && previous.as_ref().is_some_and(|p| {
                p.snapshot.setpoint_history_id == last.setpoint_history_id
                    && p.snapshot.occurred_on == last.occurred_on
                    && p.snapshot.fact_status == last.fact_status
                    && p.snapshot.findings.first().map(|f| f.setpoint_history_id)
                        == last.findings.first().map(|f| f.setpoint_history_id)
            })
        {
            continue;
        }
        let count = episode.revisions.len();
        for (index, mut snapshot) in episode.revisions.into_iter().enumerate() {
            if let Some(p) = &previous {
                if index + 1 < count && !changed_evidence(&snapshot) {
                    continue;
                }
                snapshot.status = p.snapshot.status.clone();
            }
            incidents::append(id, actor, Some(command), &snapshot).await?;
        }
    }
    for (old, keep) in existing.into_iter().zip(reused) {
        if keep {
            continue;
        }
        let mut snapshot = incidents::latest(old.id).await?.or_abort(500)?.snapshot;
        if snapshot.fact_status == "superseded" {
            continue;
        }
        snapshot.fact_status = "superseded".into();
        snapshot.ended_on = None;
        incidents::append(old.id, actor, Some(command), &snapshot).await?;
    }
    Ok(())
}

fn outside(applied: &Value, expected: &Value) -> laravel::Result<bool> {
    for metric in ["temperature", "humidity"] {
        let min = format!("{metric}_min");
        let max = format!("{metric}_max");
        let value = |limits: &Value, key: &str| -> laravel::Result<Decimal> {
            limits[key].as_str().or_abort(500)?.parse().map_err(Into::into)
        };
        if value(applied, &min)? < value(expected, &min)? || value(applied, &max)? > value(expected, &max)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(serde::Deserialize)]
struct Portion {
    id: i64,
    lot_id: i64,
    step_id: i64,
    natural: Value,
}
#[derive(db::FromRow)]
struct Active {
    id: i64,
    scope_key: String,
    manual_id: Option<i64>,
}
