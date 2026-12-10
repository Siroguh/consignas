use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    deviation_context::{self, Context},
    deviation_episodes::{self, Episode},
    incidents, plan_stages,
};

#[derive(Debug, db::FromRow)]
pub struct Claim {
    pub chamber_id: i64,
    pub lease_token: i64,
    pub generation: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Stale,
    LostLease,
}

pub struct Prepared {
    through: Timestamp,
    context: Context,
    episodes: Vec<Episode>,
}

#[derive(Debug, thiserror::Error)]
#[error("The deviation evaluation lease expired before publication")]
struct ExpiredLease;

pub async fn claim() -> laravel::Result<Option<Claim>> {
    let now = laravel::now();
    let until = now.plus(5.minutes());
    db::query!(
        "INSERT INTO deviation_work(chamber_id,available_at)
        SELECT c.id,{now} FROM chambers c WHERE c.kind <> 'terminal'
        AND EXISTS(SELECT 1 FROM lot_portions p WHERE p.chamber_id = c.id) ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    db::query!("WITH candidate AS (
            SELECT w.chamber_id,g.generation FROM deviation_work w CROSS JOIN deviation_generation g
            WHERE w.available_at <= {now} AND (w.leased_until IS NULL OR w.leased_until <= {now})
                AND (w.evaluated_generation < g.generation OR w.next_due_at <= {now})
            ORDER BY w.available_at,w.chamber_id FOR UPDATE OF w SKIP LOCKED LIMIT 1
        ) UPDATE deviation_work w SET lease_token = lease_token+1,leased_until = {until},attempts = attempts+1,last_error = NULL
        FROM candidate c WHERE w.chamber_id = c.chamber_id RETURNING w.chamber_id,w.lease_token,c.generation")
        .update_returning_as().await
}

pub async fn prepare(claim: &Claim) -> laravel::Result<Prepared> {
    let through = Timestamp::from_microsecond((laravel::now().timestamp().as_nanosecond() / 1000) as i64)?;
    let context = deviation_context::build(claim.chamber_id, through).await?;
    let episodes = deviation_episodes::calculate(&context, through)?;
    Ok(Prepared {
        through,
        context,
        episodes,
    })
}

pub async fn publish(claim: &Claim, prepared: &Prepared) -> laravel::Result<Outcome> {
    let content = json!({"context":prepared.context,"episodes":prepared.episodes});
    let hash = hex::encode(Sha256::digest(serde_json::to_vec(&content)?));
    let mut stream_hashes = serde_json::Map::new();
    for (scope, stream) in &prepared.context.streams {
        stream_hashes.insert(
            scope.clone(),
            json!(hex::encode(Sha256::digest(serde_json::to_vec(stream)?))),
        );
    }
    let stream_hashes = Value::Object(stream_hashes);
    let result = db::transaction(async |_| {
        let now = laravel::now();
        let owned = db::query!("SELECT chamber_id FROM deviation_work WHERE chamber_id = {claim.chamber_id}
            AND lease_token = {claim.lease_token} AND leased_until > {now} FOR UPDATE").scalar::<i64>().await?;
        if owned.is_none() { return Ok(Outcome::LostLease); }
        let generation = db::query!("SELECT generation FROM deviation_generation WHERE id = 1 FOR UPDATE").scalar::<i64>().await?.or_abort(500)?;
        if generation != claim.generation {
            db::query!("UPDATE deviation_work SET leased_until = NULL,available_at = {now} WHERE chamber_id = {claim.chamber_id}").update().await?;
            return Ok(Outcome::Stale);
        }
        let previous = db::query!("SELECT id,content_sha256 FROM deviation_runs WHERE chamber_id = {claim.chamber_id}
            AND sealed_at IS NOT NULL ORDER BY id DESC LIMIT 1").select_one_as::<Previous>().await?;
        if previous.as_ref().is_none_or(|previous| previous.content_sha256 != hash) {
            let actor = db::query!("SELECT id FROM actors WHERE kind = 'system' AND label = 'Condition evaluation' ORDER BY id LIMIT 1").scalar::<i64>().await?.or_abort(500)?;
            let previous_id = previous.map(|p| p.id);
            let reference_count = prepared.context.references.len() as i32;
            let result_count = prepared.episodes.len() as i32;
            let policy = prepared.context.policy_version;
            let run = db::query!("INSERT INTO deviation_runs(chamber_id,previous_id,generation,evaluated_through,recorded_at,actor_id,
                policy_version,content_sha256,stream_sha256,content,reference_count,result_count)
                VALUES ({claim.chamber_id},{previous_id},{generation},{prepared.through},{now},{actor},{policy},{hash},{stream_hashes},{content},{reference_count},{result_count}) RETURNING id")
                .insert_returning_id().await?.or_abort(500)?;
            let references: Vec<_> = prepared.context.references.iter().enumerate().map(|(ordinal,(kind,id))| {
                let mut value = json!({"ordinal":ordinal}); value[*kind] = json!(id); value
            }).collect();
            let references = json!(references);
            db::query!("INSERT INTO deviation_run_references(run_id,ordinal,portion_id,plan_revision_id,step_id,rule_id,mapping_revision_id,variant_id,observation_id,movement_revision_id,production_command_id,lot_revision_id,identity_resolution_id,summary_id)
                SELECT {run},r.ordinal,r.portion_id,r.plan_revision_id,r.step_id,r.rule_id,r.mapping_revision_id,r.variant_id,r.observation_id,r.movement_revision_id,r.production_command_id,r.lot_revision_id,r.identity_resolution_id,r.summary_id
                FROM jsonb_to_recordset({references}::jsonb) AS r(ordinal integer,portion_id bigint,plan_revision_id bigint,step_id bigint,
                    rule_id bigint,mapping_revision_id bigint,variant_id bigint,observation_id bigint,movement_revision_id bigint,production_command_id bigint,lot_revision_id bigint,identity_resolution_id bigint,summary_id bigint)").insert().await?;
            for (position,episode) in prepared.episodes.iter().enumerate() {
                let position = position as i32;
                let details = serde_json::to_value(episode)?;
                db::query!("INSERT INTO deviation_results(run_id,position,lot_id,scope_key,starts_at,ends_at,threshold_at,active,details)
                    VALUES ({run},{position},{episode.lot_id},{episode.scope_key},{episode.starts_at},{episode.ends_at},{episode.threshold_at},{episode.active},{details})").insert().await?;
            }
            reconcile(claim.chamber_id,run,actor,&stream_hashes,&prepared.episodes).await?;
            db::query!("UPDATE deviation_runs SET sealed_at = {now} WHERE id = {run}").update().await?;
        }
        let finished = laravel::now();
        let next: Option<Timestamp> = prepared.context.ongoing.then(|| finished.plus(1.minute()).timestamp());
        let updated = db::query!("UPDATE deviation_work SET evaluated_generation = {generation},last_evaluated_at = {finished},
            leased_until = NULL,next_due_at = {next},available_at = {finished},last_error = NULL
            WHERE chamber_id = {claim.chamber_id} AND lease_token = {claim.lease_token} AND leased_until > {finished}").update().await?;
        if updated != 1 { return Err(ExpiredLease.into()); }
        Ok(Outcome::Completed)
    }).await;
    match result {
        Err(error) if error.is::<ExpiredLease>() => Ok(Outcome::LostLease),
        result => result,
    }
}

async fn reconcile(
    chamber: i64,
    run: i64,
    actor: i64,
    stream_hashes: &Value,
    desired: &[Episode],
) -> laravel::Result<()> {
    let old = db::query!(
        "SELECT i.id,d.scope_key,d.starts_at,d.ends_at,d.threshold_at,d.details->>'mode' AS mode,d.details,
        calculation.stream_sha256->>d.scope_key AS stream_hash FROM incidents i
        JOIN LATERAL (SELECT fact_status,deviation_run_id,deviation_result_position FROM incident_revisions
            WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        JOIN deviation_results d ON d.run_id = r.deviation_run_id AND d.position = r.deviation_result_position
        JOIN deviation_runs calculation ON calculation.id = d.run_id
        WHERE i.chamber_id = {chamber} AND r.fact_status <> 'superseded' ORDER BY i.id"
    )
    .select_as::<Existing>()
    .await?;
    for existing in &old {
        incidents::lock(existing.id).await?;
    }
    let matches: Vec<Vec<usize>> = desired
        .iter()
        .map(|episode| {
            old.iter()
                .enumerate()
                .filter(|(_, old)| {
                    let old_start = if old.mode == "cumulative" {
                        old.threshold_at
                    } else {
                        old.starts_at
                    };
                    let new_start = if episode.mode == "cumulative" {
                        episode.threshold_at
                    } else {
                        episode.starts_at
                    };
                    old.scope_key == episode.scope_key
                        && (old.threshold_at == episode.threshold_at
                            || (old_start < episode.ends_at && new_start < old.ends_at))
                })
                .map(|(index, _)| index)
                .collect()
        })
        .collect();
    let degrees: Vec<_> = (0..old.len())
        .map(|index| matches.iter().filter(|m| m.contains(&index)).count())
        .collect();
    let mut reused = Vec::new();
    let mut created = Vec::new();
    for (position, episode) in desired.iter().enumerate() {
        let position_i32 = position as i32;
        let reuse = matches[position]
            .first()
            .copied()
            .filter(|index| matches[position].len() == 1 && degrees[*index] == 1);
        let now = laravel::now();
        let detection = format!("deviation:{run}:{position}");
        let id = if let Some(index) = reuse {
            reused.push(old[index].id);
            old[index].id
        } else {
            db::query!("INSERT INTO incidents(category,origin,chamber_id,detection_key,scope_key,actor_id,recorded_at)
                VALUES ('measured_deviation','automatic',{chamber},{detection},{episode.scope_key},{actor},{now}) RETURNING id")
                .insert_returning_id().await?.or_abort(500)?
        };
        if let Some(index) = reuse
            && old[index].details == serde_json::to_value(episode)?
            && stream_hashes[&episode.scope_key].as_str() == Some(old[index].stream_hash.as_str())
        {
            created.push(id);
            continue;
        }
        let previous = incidents::latest(id).await?;
        let metric = if episode.metric == "temperature" {
            "Temperatura"
        } else {
            "Humedad"
        };
        let title = if episode.measured_microseconds == 0 {
            format!("{metric}: falta de datos fuera del tiempo permitido")
        } else {
            format!("{metric} fuera de rango")
        };
        let snapshot = incidents::Snapshot {
            title,
            description:"Se ha alcanzado la duración permitida por la regla del plan natural del lote. La falta de datos cuenta como tiempo fuera de rango y se distingue de las mediciones. La evidencia conserva sensores, porciones, reglas y revisiones utilizadas.".into(),
            occurred_on:episode.starts_at.in_tz(plan_stages::TIMEZONE)?.date(),
            status:previous.as_ref().map_or_else(|| "open".into(),|p| p.snapshot.status.clone()),
            fact_status:if episode.active { "active" } else { "ended" }.into(),
            ended_on:if episode.active { None } else { Some(episode.ends_at.in_tz(plan_stages::TIMEZONE)?.date()) },
            responsible_actor_id:previous.and_then(|p| p.snapshot.responsible_actor_id),setpoint_history_id:None,
            deviation_run_id:Some(run),deviation_result_position:Some(position_i32),lot_ids:vec![episode.lot_id],findings:vec![],
            recalculation_run_id:Some(run),
        };
        incidents::append(id, actor, None, &snapshot).await?;
        if matches[position].is_empty() {
            let scope = &episode.scope_key;
            let start = if episode.mode == "cumulative" {
                episode.threshold_at
            } else {
                episode.starts_at
            };
            db::query!("INSERT INTO deviation_incident_links(run_id,previous_incident_id,next_incident_id,relation)
                SELECT {run},i.id,{id},'recomputed' FROM incidents i
                JOIN LATERAL(SELECT * FROM incident_revisions WHERE incident_id=i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
                JOIN deviation_results d ON d.run_id=r.deviation_run_id AND d.position=r.deviation_result_position
                WHERE i.chamber_id={chamber} AND i.id<>{id} AND r.fact_status='superseded' AND d.scope_key={scope}
                AND (d.threshold_at={episode.threshold_at} OR
                    (CASE WHEN d.details->>'mode'='cumulative' THEN d.threshold_at ELSE d.starts_at END < {episode.ends_at} AND {start}<d.ends_at))")
                .insert().await?;
        }
        created.push(id);
    }
    for existing in &old {
        if reused.contains(&existing.id) {
            continue;
        }
        let mut snapshot = incidents::latest(existing.id).await?.or_abort(500)?.snapshot;
        snapshot.fact_status = "superseded".into();
        snapshot.ended_on = None;
        snapshot.recalculation_run_id = Some(run);
        incidents::append(existing.id, actor, None, &snapshot).await?;
    }
    for (position, indices) in matches.iter().enumerate() {
        for index in indices {
            let previous = old[*index].id;
            let next = created[position];
            if previous == next {
                continue;
            }
            let relation = if indices.len() > 1 {
                "merged"
            } else if degrees[*index] > 1 {
                "split"
            } else {
                "recomputed"
            };
            db::query!(
                "INSERT INTO deviation_incident_links(run_id,previous_incident_id,next_incident_id,relation)
                VALUES ({run},{previous},{next},{relation})"
            )
            .insert()
            .await?;
        }
    }
    Ok(())
}

pub async fn run(limit: u32) -> laravel::Result<u32> {
    let mut completed = 0;
    for _ in 0..limit {
        let Some(claim) = claim().await? else {
            break;
        };
        let result = async { publish(&claim, &prepare(&claim).await?).await }.await;
        match result {
            Ok(Outcome::Completed) => completed += 1,
            Ok(_) => (),
            Err(error) => {
                tracing::error!(chamber_id = claim.chamber_id,%error,"Deviation evaluation failed");
                let retry_at = laravel::now().plus(1.minute());
                db::query!("UPDATE deviation_work SET leased_until = NULL,available_at = {retry_at},last_error = 'evaluation_failed'
                    WHERE chamber_id = {claim.chamber_id} AND lease_token = {claim.lease_token}").update().await?;
            }
        }
    }
    Ok(completed)
}

pub async fn show(run: i64) -> laravel::Result<Value> {
    db::query!("SELECT to_jsonb(r) FROM deviation_runs r WHERE id = {run} AND sealed_at IS NOT NULL")
        .scalar::<Value>()
        .await?
        .or_abort(404)
}

#[derive(db::FromRow)]
struct Previous {
    id: i64,
    content_sha256: String,
}
#[derive(db::FromRow)]
struct Existing {
    id: i64,
    scope_key: String,
    starts_at: Timestamp,
    ends_at: Timestamp,
    threshold_at: Timestamp,
    mode: String,
    #[db(json)]
    details: Value,
    stream_hash: String,
}
