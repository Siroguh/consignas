use laravel::db;
use laravel::prelude::*;
use laravel::str::{self, Uuid};
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::production_commands as commands;

#[derive(Serialize)]
pub struct Note {
    pub title: String,
    pub description: String,
    pub occurred_on: Option<Date>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Snapshot {
    pub title: String,
    pub description: String,
    pub occurred_on: Date,
    pub status: String,
    pub fact_status: String,
    pub ended_on: Option<Date>,
    pub setpoint_history_id: Option<i64>,
    pub deviation_run_id: Option<i64>,
    pub deviation_result_position: Option<i32>,
    pub recalculation_run_id: Option<i64>,
    pub lot_ids: Vec<i64>,
    pub findings: Vec<Finding>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Finding {
    pub lot_id: i64,
    pub portion_id: i64,
    pub plan_version_id: i64,
    pub step_id: i64,
    pub setpoint_history_id: i64,
    pub expected_limits: Value,
    pub applied_limits: Value,
}

#[derive(Deserialize)]
pub struct Revision {
    pub id: i64,
    pub revision: i32,
    #[serde(flatten)]
    pub snapshot: Snapshot,
}

pub async fn create(lot: i64, actor: i64, key: Uuid, note: &Note) -> laravel::Result<Value> {
    validate(note)?;
    let payload = json!({"operation":"incident_create","lot_id":lot,"input":note});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(key, &payload).await? {
            return Ok(receipt);
        }
        db::query!("SELECT id FROM lots WHERE id = {lot}")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        let on = note.occurred_on.unwrap_or(commands::today()?);
        let command = commands::begin(key, actor, "incident", on, "Anotación de producción", &payload).await?;
        let now = laravel::now();
        let id = db::query!(
            "INSERT INTO incidents(category,origin,actor_id,recorded_at)
            VALUES ('observation','manual',{actor},{now}) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .or_abort(500)?;
        append(
            id,
            actor,
            Some(command),
            &Snapshot {
                title: note.title.trim().into(),
                description: note.description.trim().into(),
                occurred_on: on,
                status: "open".into(),
                fact_status: "recorded".into(),
                ended_on: None,
                setpoint_history_id: None,
                deviation_run_id: None,
                deviation_result_position: None,
                recalculation_run_id: None,
                lot_ids: vec![lot],
                findings: vec![],
            },
        )
        .await?;
        commands::seal(command, show(id).await?).await
    })
    .await
}

pub async fn edit(id: i64, actor: i64, key: Uuid, expected: i32, note: &Note) -> laravel::Result<Value> {
    validate(note)?;
    let payload = json!({"operation":"incident_edit","incident_id":id,"input":note,"expected_revision":expected});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(key, &payload).await? {
            return Ok(receipt);
        }
        let origin = lock_visible(id).await?;
        if origin != "manual" {
            return Err(laravel::abort(409));
        }
        let previous = latest(id).await?.or_abort(404)?;
        check_revision(&previous, expected)?;
        let mut snapshot = previous.snapshot;
        snapshot.title = note.title.trim().into();
        snapshot.description = note.description.trim().into();
        if let Some(on) = note.occurred_on {
            snapshot.occurred_on = on;
        }
        let command = commands::begin(
            key,
            actor,
            "incident",
            commands::today()?,
            "Edición de anotación",
            &payload,
        )
        .await?;
        append(id, actor, Some(command), &snapshot).await?;
        commands::seal(command, show(id).await?).await
    })
    .await
}

pub async fn manage(id: i64, actor: i64, key: Uuid, expected: i32, status: &str) -> laravel::Result<Value> {
    if !matches!(status, "open" | "following" | "closed") {
        invalid!(status => "Estado no válido.");
    }
    let payload = json!({"operation":"incident_status","incident_id":id,"status":status,"expected_revision":expected});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(key, &payload).await? {
            return Ok(receipt);
        }
        lock_visible(id).await?;
        let previous = latest(id).await?.or_abort(404)?;
        check_revision(&previous, expected)?;
        let mut snapshot = previous.snapshot;
        snapshot.status = status.into();
        let command = commands::begin(
            key,
            actor,
            "incident",
            commands::today()?,
            "Cambio de estado de gestión",
            &payload,
        )
        .await?;
        append(id, actor, Some(command), &snapshot).await?;
        commands::seal(command, show(id).await?).await
    })
    .await
}

pub async fn action(
    id: i64,
    actor: i64,
    key: Uuid,
    correction: Option<(Uuid, i32)>,
    description: &str,
) -> laravel::Result<Value> {
    if description.trim().is_empty() || description.chars().count() > 10000 {
        invalid!(description => "Escribe una descripción de hasta 10000 caracteres.");
    }
    let (action, expected) = correction.unzip();
    let payload = json!({"operation":"incident_action","incident_id":id,"action_id":action,
        "description":description,"expected_revision":expected});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(key, &payload).await? { return Ok(receipt); }
        lock_visible(id).await?;
        let previous = if let Some(action) = action {
            Some(db::query!("SELECT id, revision FROM incident_action_revisions WHERE incident_id = {id} AND action_id = {action}
                ORDER BY revision DESC LIMIT 1").select_one_as::<ActionRevision>().await?.or_abort(404)?)
        } else { None };
        if expected.is_some_and(|expected| previous.as_ref().map_or(0, |row| row.revision) != expected) { return Err(laravel::abort(409)); }
        let revision = previous.as_ref().map_or(1, |row| row.revision + 1);
        let previous_id = previous.map(|row| row.id);
        let action_id = action.unwrap_or_else(str::uuid);
        let now = laravel::now();
        let command = commands::begin(key, actor, "incident_action", commands::today()?, "Actuación de incidencia", &payload).await?;
        db::query!("INSERT INTO incident_action_revisions(incident_id,action_id,revision,previous_id,description,actor_id,recorded_at,command_id)
            VALUES ({id},{action_id},{revision},{previous_id},{description},{actor},{now},{command})").insert().await?;
        commands::seal(command, json!({"incident_id":id,"action_id":action_id,"revision":revision,"description":description})).await
    }).await
}

pub async fn delete(id: i64, actor: i64, key: Uuid, expected: i32, reason: &str) -> laravel::Result<Value> {
    let payload = json!({"operation":"incident_delete","incident_id":id,"expected_revision":expected,"reason":reason});
    db::transaction(async |_| {
        if let Some(receipt) = commands::replay(key, &payload).await? {
            return Ok(receipt);
        }
        lock_visible(id).await?;
        check_revision(&latest(id).await?.or_abort(404)?, expected)?;
        let command = commands::begin(key, actor, "incident", commands::today()?, reason, &payload).await?;
        db::query!("INSERT INTO incident_deletions(incident_id,command_id) VALUES({id},{command})")
            .insert()
            .await?;
        commands::seal(
            command,
            json!({"incident_id":id,"deleted":true,"revision":expected,"operation_id":command}),
        )
        .await
    })
    .await
}

// Reconciliation still tracks deleted automatic episodes so the same evidence cannot recreate them.
async fn lock_visible(id: i64) -> laravel::Result<String> {
    let origin = lock(id).await?;
    if db::query!("SELECT incident_id FROM incident_deletions WHERE incident_id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    Ok(origin)
}

pub async fn lock(id: i64) -> laravel::Result<String> {
    db::query!("SELECT origin FROM incidents WHERE id = {id} FOR UPDATE")
        .scalar::<String>()
        .await?
        .or_abort(404)
}

pub async fn latest(id: i64) -> laravel::Result<Option<Revision>> {
    let value = db::query!("SELECT to_jsonb(r) || jsonb_build_object(
        'lot_ids', COALESCE((SELECT jsonb_agg(lot_id ORDER BY lot_id) FROM incident_lots WHERE revision_id = r.id),'[]'::jsonb),
        'findings', COALESCE((SELECT jsonb_agg(to_jsonb(f) ORDER BY portion_id) FROM incident_findings f WHERE revision_id = r.id),'[]'::jsonb))
        FROM incident_revisions r WHERE incident_id = {id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1")
        .scalar::<Value>().await?;
    value.map(serde_json::from_value).transpose().map_err(Into::into)
}

pub async fn append(id: i64, actor: i64, command: Option<i64>, snapshot: &Snapshot) -> laravel::Result<i64> {
    let previous = latest(id).await?;
    let revision = previous.as_ref().map_or(1, |row| row.revision + 1);
    let previous_id = previous.map(|row| row.id);
    let now = laravel::now();
    let target_count = snapshot.lot_ids.len() as i32;
    let finding_count = snapshot.findings.len() as i32;
    let revision_id = db::query!("INSERT INTO incident_revisions(incident_id,revision,previous_id,title,description,occurred_on,
        status,fact_status,ended_on,actor_id,recorded_at,command_id,setpoint_history_id,target_count,finding_count,deviation_run_id,deviation_result_position,recalculation_run_id,deviation_evidence)
        VALUES ({id},{revision},{previous_id},{snapshot.title},{snapshot.description},{snapshot.occurred_on},{snapshot.status},
            {snapshot.fact_status},{snapshot.ended_on},{actor},{now},{command},{snapshot.setpoint_history_id},{target_count},{finding_count},{snapshot.deviation_run_id},{snapshot.deviation_result_position},{snapshot.recalculation_run_id},
            (SELECT to_jsonb(d) FROM alerts d WHERE d.incident_id={id})) RETURNING id")
        .insert_returning_id().await?.or_abort(500)?;
    for lot in &snapshot.lot_ids {
        db::query!("INSERT INTO incident_lots(revision_id,lot_id) VALUES ({revision_id},{lot})")
            .insert()
            .await?;
    }
    for f in &snapshot.findings {
        db::query!("INSERT INTO incident_findings(revision_id,lot_id,portion_id,plan_version_id,step_id,setpoint_history_id,expected_limits,applied_limits)
            VALUES ({revision_id},{f.lot_id},{f.portion_id},{f.plan_version_id},{f.step_id},{f.setpoint_history_id},{f.expected_limits},{f.applied_limits})").insert().await?;
    }
    db::query!("UPDATE incident_revisions SET sealed_at = {now} WHERE id = {revision_id}")
        .update()
        .await?;
    Ok(revision_id)
}

pub async fn show(id: i64) -> laravel::Result<Value> {
    let data = db::query!("SELECT (to_jsonb(i)-'actor_id') || (to_jsonb(r)-'id'-'actor_id'-'recorded_at'-'responsible_actor_id') || jsonb_build_object(
        'revision_id',r.id,'category_name',c.name,'updated_at',r.recorded_at,
        'new_evidence_since_closure',r.status='closed' AND EXISTS(SELECT 1 FROM incident_revisions managed
            WHERE managed.id=(SELECT id FROM incident_revisions WHERE incident_id=i.id AND command_id IS NOT NULL AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1)
            AND (managed.deviation_evidence IS DISTINCT FROM r.deviation_evidence OR managed.deviation_run_id IS DISTINCT FROM r.deviation_run_id OR managed.fact_status IS DISTINCT FROM r.fact_status OR managed.setpoint_history_id IS DISTINCT FROM r.setpoint_history_id)),
        'deviation',COALESCE((SELECT to_jsonb(d) FROM alerts d WHERE d.incident_id=i.id),(SELECT to_jsonb(d) FROM deviation_results d WHERE d.run_id = r.deviation_run_id AND d.position = r.deviation_result_position)),
        'recalculation_links',COALESCE((SELECT jsonb_agg(to_jsonb(link) ORDER BY link.run_id,link.previous_incident_id,link.next_incident_id)
            FROM deviation_incident_links link WHERE link.previous_incident_id = i.id OR link.next_incident_id = i.id),'[]'::jsonb),
        'lots', COALESCE((SELECT jsonb_agg(jsonb_build_object('id',l.id,'code',l.code) ORDER BY l.id)
            FROM incident_lots t JOIN effective_lots l ON l.id = t.lot_id WHERE t.revision_id = r.id),'[]'::jsonb),
        'findings',COALESCE((SELECT jsonb_agg(to_jsonb(f) || jsonb_build_object('quantity',p.quantity::text,'unit',l.unit) ORDER BY f.portion_id)
            FROM incident_findings f JOIN lot_portions p ON p.id = f.portion_id JOIN lots l ON l.id = f.lot_id WHERE f.revision_id = r.id),'[]'::jsonb))
        FROM incidents i JOIN incident_categories c ON c.code = i.category
        JOIN LATERAL (SELECT * FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        WHERE i.id = {id} AND NOT EXISTS(SELECT 1 FROM incident_deletions WHERE incident_id=i.id)").scalar::<Value>().await?.or_abort(404)?;
    Ok(json!({"data":data}))
}

#[derive(Default)]
pub struct Criteria {
    pub chamber: Option<i64>,
    pub lot: Option<i64>,
    pub fact_status: Option<String>,
    pub status: Option<String>,
    pub new_evidence: Option<bool>,
}

impl From<Option<i64>> for Criteria {
    fn from(lot: Option<i64>) -> Self {
        Self { lot, ..Self::default() }
    }
}

pub async fn list(criteria: impl Into<Criteria>, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    let Criteria {
        lot,
        chamber,
        fact_status,
        status,
        new_evidence,
    } = criteria.into();
    let take = i64::from(limit) + 1;
    let mut data = db::query!("SELECT jsonb_build_object('id',i.id,'chamber_id',i.chamber_id,'category',i.category,'category_name',c.name,'origin',i.origin,
        'title',r.title,'description',r.description,'occurred_on',r.occurred_on,'status',r.status,'fact_status',r.fact_status,'revision',r.revision,
        'new_evidence_since_closure',e.new_evidence,
        'lots',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',l.id,'code',l.code) ORDER BY l.id) FROM incident_lots t JOIN effective_lots l ON l.id = t.lot_id WHERE t.revision_id = r.id),'[]'::jsonb))
        FROM incidents i JOIN incident_categories c ON c.code = i.category
        JOIN LATERAL (SELECT * FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
        CROSS JOIN LATERAL (SELECT r.status='closed' AND EXISTS(SELECT 1 FROM incident_revisions managed
            WHERE managed.id=(SELECT id FROM incident_revisions WHERE incident_id=i.id AND command_id IS NOT NULL AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1)
            AND (managed.deviation_evidence IS DISTINCT FROM r.deviation_evidence OR managed.deviation_run_id IS DISTINCT FROM r.deviation_run_id OR managed.fact_status IS DISTINCT FROM r.fact_status OR managed.setpoint_history_id IS DISTINCT FROM r.setpoint_history_id)) AS new_evidence) e
        WHERE ({fact_status}::text IS NULL OR r.fact_status={fact_status})
            AND NOT EXISTS(SELECT 1 FROM incident_deletions WHERE incident_id=i.id)
            AND ({chamber}::bigint IS NULL OR i.chamber_id={chamber})
            AND ({status}::text IS NULL OR r.status={status})
            AND ({new_evidence}::boolean IS NULL OR e.new_evidence={new_evidence})
            AND ({before}::bigint IS NULL OR i.id < {before}) AND ({lot}::bigint IS NULL OR EXISTS(
            SELECT 1 FROM incident_revisions h JOIN incident_lots t ON t.revision_id = h.id WHERE h.incident_id = i.id AND t.lot_id = {lot}))
        ORDER BY i.id DESC LIMIT {take}").select_as::<Value>().await?;
    let more = data.len() > limit as usize;
    data.truncate(limit as usize);
    let next = more.then(|| data.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(json!({"data":data,"next_before":next}))
}

pub async fn history(id: i64, before: Option<i32>, limit: u32) -> laravel::Result<Value> {
    show(id).await?;
    let take = i64::from(limit) + 1;
    let mut rows = db::query!("SELECT (to_jsonb(r)-'responsible_actor_id'-'actor_id') || jsonb_build_object(
        'lots',COALESCE((SELECT jsonb_agg(lot_id ORDER BY lot_id) FROM incident_lots WHERE revision_id = r.id),'[]'::jsonb),
        'findings',COALESCE((SELECT jsonb_agg(to_jsonb(f) ORDER BY portion_id) FROM incident_findings f WHERE revision_id = r.id),'[]'::jsonb))
        FROM incident_revisions r
        WHERE incident_id = {id} AND sealed_at IS NOT NULL AND ({before}::integer IS NULL OR revision < {before})
        ORDER BY revision DESC LIMIT {take}").select_as::<Value>().await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more
        .then(|| rows.last().and_then(|row| row["revision"].as_i64()))
        .flatten();
    Ok(json!({"data":rows,"next_before":next}))
}

pub async fn actions(id: i64, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    action_rows(id, None, before, limit, false).await
}

pub async fn current_actions(id: i64, action: Option<Uuid>, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    action_rows(id, action, before, limit, true).await
}

pub async fn action_history(id: i64, action: Uuid, before: Option<i64>, limit: u32) -> laravel::Result<Value> {
    action_rows(id, Some(action), before, limit, false).await
}

async fn action_rows(
    id: i64,
    action: Option<Uuid>,
    before: Option<i64>,
    limit: u32,
    current: bool,
) -> laravel::Result<Value> {
    show(id).await?;
    if let Some(action) = action {
        db::query!(
            "SELECT id FROM incident_action_revisions WHERE incident_id = {id} AND action_id = {action} LIMIT 1"
        )
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    }
    let take = i64::from(limit) + 1;
    let mut rows = db::query!(
        "SELECT to_jsonb(r)-'actor_id' FROM incident_action_revisions r
        WHERE r.incident_id = {id} AND ({action}::uuid IS NULL OR r.action_id = {action})
        AND (NOT {current} OR NOT EXISTS (SELECT 1 FROM incident_action_revisions newer
            WHERE newer.incident_id = r.incident_id AND newer.action_id = r.action_id AND newer.revision > r.revision))
        AND ({before}::bigint IS NULL OR r.id < {before}) ORDER BY r.id DESC LIMIT {take}"
    )
    .select_as::<Value>()
    .await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more.then(|| rows.last().and_then(|row| row["id"].as_i64())).flatten();
    Ok(json!({"data":rows,"next_before":next}))
}

fn validate(note: &Note) -> laravel::Result<()> {
    if note.title.trim().is_empty() || note.title.chars().count() > 255 {
        invalid!(title => "Escribe un título de hasta 255 caracteres.");
    }
    if note.description.trim().is_empty() || note.description.chars().count() > 10000 {
        invalid!(description => "Escribe una descripción de hasta 10000 caracteres.");
    }
    let today = commands::today()?;
    if note.occurred_on.is_some_and(|on| on.year() < 1 || on > today) {
        invalid!(occurred_on => "La fecha no puede estar en el futuro.");
    }
    Ok(())
}

fn check_revision(previous: &Revision, expected: i32) -> laravel::Result<()> {
    if expected != previous.revision {
        return Err(laravel::abort(409));
    }
    Ok(())
}

#[derive(db::FromRow)]
struct ActionRevision {
    id: i64,
    revision: i32,
}
