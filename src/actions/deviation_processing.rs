use laravel::{db, prelude::*, time::Timestamp};
use serde_json::{Value, json};

use super::{
    conditions,
    deviation_context::{self, POLICY},
    deviation_episodes::{self, Episode},
    incidents, plan_stages,
};

#[derive(Debug, db::FromRow)]
pub struct Claim {
    pub chamber_id: i64,
    pub lease_token: i64,
    input_version: i64,
    evaluated_through: Option<Timestamp>,
    pending_from: Option<Timestamp>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Stale,
    LostLease,
}

pub struct Prepared {
    through: Timestamp,
    frontier: Option<Timestamp>,
    ongoing: bool,
    episodes: Vec<Episode>,
    authority: Value,
}

#[derive(Debug, thiserror::Error)]
#[error("The evaluation lease expired before publication")]
struct ExpiredLease;

pub async fn claim() -> laravel::Result<Option<Claim>> {
    let now = laravel::now();
    let until = now.plus(5.minutes());
    db::query!("WITH candidate AS (
            SELECT chamber_id FROM deviation_work WHERE available_at<={now} AND (leased_until IS NULL OR leased_until<={now})
                AND (evaluated_generation<input_version OR next_due_at<={now})
            ORDER BY available_at,chamber_id FOR UPDATE SKIP LOCKED LIMIT 1
        ) UPDATE deviation_work w SET lease_token=lease_token+1,leased_until={until},attempts=attempts+1,last_error=NULL
        FROM candidate c WHERE w.chamber_id=c.chamber_id RETURNING w.chamber_id,w.lease_token,w.input_version,w.evaluated_through,w.pending_from")
        .update_returning_as().await
}

pub async fn prepare(claim: &Claim) -> laravel::Result<Prepared> {
    let through = conditions::closed_at(laravel::now().timestamp().checked_sub(2.minutes())?)?;
    let chamber = claim.chamber_id;
    let frontier = claim
        .evaluated_through
        .map(|last| last.min(claim.pending_from.unwrap_or(last)))
        .filter(|t| t.as_second() > 0);
    let since = if let Some(at) = frontier {
        // Include the complete origin of every episode that can cross this cut.
        let start=db::query!("WITH horizons AS (
            SELECT coalesce(r.window_hours,r.duration_hours)*60+coalesce((r.response->>'recovery_minutes')::numeric,0) AS minutes
            FROM plan_deviation_rules r JOIN chamber_plan_intervals i ON i.plan_version_id=r.version_id
            WHERE i.revision_id=(SELECT id FROM chamber_plan_revisions WHERE chamber_id={chamber} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1)
            AND (i.ends_at IS NULL OR i.ends_at>={at})
            UNION ALL SELECT coalesce(rule->>'window_minutes',rule->>'duration_minutes')::numeric+coalesce((rule->'response'->>'recovery_minutes')::numeric,0)
            FROM (SELECT rules,lead(effective_at) OVER (ORDER BY revision) AS until FROM alert_rule_versions WHERE chamber_id={chamber}) v
            CROSS JOIN LATERAL jsonb_array_elements(v.rules) rule WHERE v.until IS NULL OR v.until>={at})
            SELECT least({at}::timestamptz-coalesce(max(minutes),0)::double precision*interval '1 minute',
                (SELECT min(least(starts_at,(details->>'replay_from')::timestamptz)) FROM alerts
                 WHERE chamber_id={chamber} AND NOT withdrawn AND (active OR ends_at>={at}))) FROM horizons")
            .scalar::<Timestamp>().await?.or_abort(500)?;
        Some(conditions::closed_at(start)?)
    } else {
        None
    };
    let context = deviation_context::period(chamber, since, through).await?;
    let mut episodes = deviation_episodes::calculate(&context, through, claim.evaluated_through)?;
    let sensors = deviation_episodes::sensors(chamber, since, through, claim.evaluated_through, &mut episodes).await?;
    episodes.retain(|e| frontier.is_none_or(|t| e.ends_at >= t));
    Ok(Prepared {
        through,
        frontier,
        ongoing: context.ongoing || sensors,
        episodes,
        authority: json!(context.authority),
    })
}

pub async fn publish(claim: &Claim, prepared: &Prepared) -> laravel::Result<Outcome> {
    let chamber = claim.chamber_id;
    let result=db::transaction(async |_| {
        let now=laravel::now();
        let owned=db::query!("SELECT input_version FROM deviation_work WHERE chamber_id={chamber} AND lease_token={claim.lease_token}
            AND leased_until>{now} FOR UPDATE").scalar::<i64>().await?;
        let Some(version)=owned else{return Ok(Outcome::LostLease)};
        if version!=claim.input_version {
            db::query!("UPDATE deviation_work SET leased_until=NULL,available_at={now} WHERE chamber_id={chamber}").update().await?;
            return Ok(Outcome::Stale);
        }
        reconcile(chamber,prepared).await?;
        let finished=laravel::now();
        let next=prepared.ongoing.then(||prepared.through.checked_add(7.minutes())).transpose()?;
        let updated=db::query!("UPDATE deviation_work SET evaluated_generation={version},last_evaluated_at={finished},evaluated_through={prepared.through},
            pending_from=NULL,leased_until=NULL,next_due_at={next},available_at={finished},last_error=NULL
            WHERE chamber_id={chamber} AND lease_token={claim.lease_token} AND leased_until>{finished}").update().await?;
        if updated!=1{return Err(ExpiredLease.into());}
        Ok(Outcome::Completed)
    }).await;
    match result {
        Err(error) if error.is::<ExpiredLease>() => Ok(Outcome::LostLease),
        other => other,
    }
}

#[derive(db::FromRow)]
struct Existing {
    id: i64,
    incident_id: Option<i64>,
    scope_key: String,
    starts_at: Timestamp,
    threshold_at: Timestamp,
    ends_at: Timestamp,
    active: bool,
    #[db(json)]
    details: Value,
}

impl Existing {
    async fn preserve(&self) -> laravel::Result<()> {
        if self.incident_id.is_none() {
            let now = laravel::now();
            db::query!("INSERT INTO alert_corrections(alert_id,recorded_at,evidence) SELECT id,{now},to_jsonb(a) FROM alerts a WHERE id={self.id}").insert().await?;
        }
        Ok(())
    }

    fn overlaps(&self, e: &Episode) -> bool {
        let cumulative = e.mode == "cumulative";
        let old = if cumulative { self.threshold_at } else { self.starts_at };
        let new = if cumulative { e.threshold_at } else { e.starts_at };
        self.scope_key == e.scope_key
            && (self.threshold_at == e.threshold_at || (old < e.ends_at && new < self.ends_at))
    }
}

async fn reconcile(chamber: i64, p: &Prepared) -> laravel::Result<()> {
    let old=db::query!("SELECT id,incident_id,scope_key,starts_at,ends_at,threshold_at,active,details FROM alerts
        WHERE chamber_id={chamber} AND NOT withdrawn AND ({p.frontier}::timestamptz IS NULL OR active OR ends_at>={p.frontier}) ORDER BY id").select_as::<Existing>().await?;
    if p.episodes.is_empty() && old.is_empty() {
        return Ok(());
    }
    let actor =
        db::query!("SELECT id FROM actors WHERE kind='system' AND label='Condition evaluation' ORDER BY id LIMIT 1")
            .scalar::<i64>()
            .await?
            .or_abort(500)?;
    for id in old.iter().filter_map(|v| v.incident_id) {
        incidents::lock(id).await?;
    }
    let mut degrees = vec![0; old.len()];
    let matches: Vec<Vec<_>> = p
        .episodes
        .iter()
        .map(|e| {
            old.iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    if !v.overlaps(e) {
                        return None;
                    }
                    degrees[i] += 1;
                    Some(i)
                })
                .collect()
        })
        .collect();
    let mut reused = vec![false; old.len()];
    for (episode, indices) in p.episodes.iter().zip(matches) {
        let previous = match indices.as_slice() {
            &[i] if degrees[i] == 1 && old[i].incident_id.is_some() == episode.open_incident => {
                reused[i] = true;
                Some(&old[i])
            }
            _ => None,
        };
        let incident = store(chamber, actor, episode, previous).await?;
        let Some(next) = incident.filter(|_| previous.is_none()) else {
            continue;
        };
        if indices.is_empty() {
            let start = if episode.mode == "cumulative" {
                episode.threshold_at
            } else {
                episode.starts_at
            };
            db::query!("INSERT INTO deviation_incident_links(previous_incident_id,next_incident_id,relation)
                SELECT incident_id,{next},'recomputed' FROM alerts WHERE chamber_id={chamber} AND withdrawn AND incident_id IS NOT NULL
                AND scope_key={episode.scope_key} AND (threshold_at={episode.threshold_at} OR
                (CASE WHEN details->>'mode'='cumulative' THEN threshold_at ELSE starts_at END < {episode.ends_at} AND {start}<ends_at))").insert().await?;
        }
        for &i in &indices {
            let Some(prior) = old[i].incident_id else { continue };
            let relation = if indices.len() > 1 {
                "merged"
            } else if degrees[i] > 1 {
                "split"
            } else {
                "recomputed"
            };
            db::query!("INSERT INTO deviation_incident_links(previous_incident_id,next_incident_id,relation) VALUES ({prior},{next},{relation})").insert().await?;
        }
    }
    for (existing, keep) in old.iter().zip(reused) {
        if keep {
            continue;
        }
        existing.preserve().await?;
        db::query!("UPDATE alerts SET withdrawn=true,active=false,details=details || jsonb_build_object('active',false,'withdrawal_authority',{p.authority}::jsonb,'withdrawal_policy',{POLICY}::text) WHERE id={existing.id}").update().await?;
        if let Some(id) = existing.incident_id {
            let mut snapshot = incidents::latest(id).await?.or_abort(500)?.snapshot;
            snapshot.fact_status = "superseded".into();
            snapshot.ended_on = None;
            snapshot.description =
                "Hecho retirado al reevaluar los datos y las reglas aplicables. Se conserva la conclusión anterior."
                    .into();
            snapshot.recalculation_run_id = None;
            incidents::append(id, actor, None, &snapshot).await?;
        }
    }
    Ok(())
}

async fn store(chamber: i64, actor: i64, e: &Episode, previous: Option<&Existing>) -> laravel::Result<Option<i64>> {
    let details = json!(e);
    let mut incident = previous.and_then(|v| v.incident_id);
    if let Some(old) = previous {
        if old.details == details {
            return Ok(incident);
        }
        // The replay boundary is a lookup hint, not evidence about the confirmed period.
        let mut published = old.details.clone();
        published["replay_from"] = details["replay_from"].clone();
        let progress = published == details
            || (old.active
                && e.active
                && e.ends_at > old.ends_at
                && old.starts_at == e.starts_at
                && old.threshold_at == e.threshold_at
                && e.previous_digest
                    .as_deref()
                    .is_some_and(|digest| old.details["exposure_digest"] == digest)
                && old.details["rule"] == details["rule"]
                && old.details["authority"] == details["authority"]
                && (old.details["unknown_microseconds"] == 0) == (e.unknown_microseconds == 0)
                && old.details["unknown_microseconds"]
                    .as_i64()
                    .is_some_and(|n| n <= e.unknown_microseconds)
                && old.details["measured_microseconds"]
                    .as_i64()
                    .is_some_and(|n| n <= e.measured_microseconds));
        if !progress {
            old.preserve().await?;
        }
        db::query!("UPDATE alerts SET starts_at={e.starts_at},threshold_at={e.threshold_at},ends_at={e.ends_at},active={e.active},
            policy_version={POLICY},details={details} WHERE id={old.id}").update().await?;
        if progress {
            return Ok(incident);
        }
    } else {
        if e.open_incident {
            let key = format!("alert:{}", laravel::str::uuid());
            let category = match e.condition.as_str() {
                "plan_outside" => "measured_deviation",
                "missing" | "invalid" => "coverage_gap",
                _ => "sensor_condition",
            };
            let now = laravel::now();
            incident = Some(
                db::query!(
                    "INSERT INTO incidents(category,origin,chamber_id,detection_key,scope_key,actor_id,recorded_at)
                VALUES ({category},'automatic',{chamber},{key},{e.scope_key},{actor},{now}) RETURNING id"
                )
                .insert_returning_id()
                .await?
                .or_abort(500)?,
            );
        }
        db::query!("INSERT INTO alerts(incident_id,chamber_id,lot_id,sensor_id,scope_key,policy_version,severity,condition,starts_at,threshold_at,ends_at,active,details)
            VALUES ({incident},{chamber},{e.lot_id},{e.sensor_id},{e.scope_key},{POLICY},{e.severity},{e.condition},{e.starts_at},{e.threshold_at},{e.ends_at},{e.active},{details})").insert().await?;
    }
    if let Some(id) = incident {
        let status = incidents::latest(id)
            .await?
            .map_or_else(|| "open".into(), |v| v.snapshot.status);
        incidents::append(
            id,
            actor,
            None,
            &incidents::Snapshot {
                title: e.title.clone(),
                description: if e.sensor_id.is_some() {
                    "Se alcanzó el umbral configurado para el sensor de la cámara."
                } else {
                    "Se alcanzó el umbral medido del plan natural del lote."
                }
                .into(),
                occurred_on: e.starts_at.in_tz(plan_stages::TIMEZONE)?.date(),
                status,
                fact_status: if e.active { "active" } else { "ended" }.into(),
                ended_on: if e.active {
                    None
                } else {
                    Some(e.ends_at.in_tz(plan_stages::TIMEZONE)?.date())
                },
                setpoint_history_id: None,
                deviation_run_id: None,
                deviation_result_position: None,
                recalculation_run_id: None,
                lot_ids: e.lot_id.into_iter().collect(),
                findings: vec![],
            },
        )
        .await?;
    }
    Ok(incident)
}

pub async fn run(limit: u32) -> laravel::Result<u32> {
    let mut completed = 0;
    for _ in 0..limit {
        let Some(claim) = claim().await? else { break };
        let result = async { publish(&claim, &prepare(&claim).await?).await }.await;
        match result {
            Ok(Outcome::Completed) => completed += 1,
            Ok(_) => (),
            Err(error) => {
                tracing::error!(chamber_id=claim.chamber_id,%error,"Alert evaluation failed");
                let retry_at = laravel::now().plus(1.minute());
                db::query!(
                    "UPDATE deviation_work SET leased_until=NULL,available_at={retry_at},last_error='evaluation_failed'
                    WHERE chamber_id={claim.chamber_id} AND lease_token={claim.lease_token}"
                )
                .update()
                .await?;
            }
        }
    }
    Ok(completed)
}

pub async fn show(run: i64) -> laravel::Result<Value> {
    db::query!("SELECT to_jsonb(r)-'actor_id' FROM deviation_runs r WHERE id={run} AND sealed_at IS NOT NULL")
        .scalar::<Value>()
        .await?
        .or_abort(404)
}
