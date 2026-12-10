use laravel::db;
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use super::{chamber_plans, plan_stages, production_commands};

#[derive(db::FromRow)]
pub struct Control {
    pub revision: i64,
    pub reference_lot_id: Option<i64>,
    pub active_manual_id: Option<i64>,
    pub last_operation_on: Option<Date>,
    #[db(json)]
    pub snapshot: Option<Value>,
}

pub async fn lock(chamber: i64) -> laravel::Result<()> {
    // Keep chamber writes serialized while allowing evaluation to retain foreign-key evidence...
    db::query!("SELECT id FROM chambers WHERE id = {chamber} FOR NO KEY UPDATE")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    db::query!("INSERT INTO chamber_controls(chamber_id) VALUES ({chamber}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    Ok(())
}

pub async fn load(chamber: i64) -> laravel::Result<Control> {
    db::query!("SELECT revision, reference_lot_id, active_manual_id, last_operation_on, snapshot FROM chamber_controls WHERE chamber_id = {chamber}")
        .select_one_as().await?.or_abort(404)
}

pub async fn current(chamber: i64) -> laravel::Result<Value> {
    db::transaction(async |_| {
        lock(chamber).await?;
        sync(
            chamber,
            production_commands::today()?,
            system_actor().await?,
            "synchronized",
            None,
        )
        .await
    })
    .await
}

pub async fn sync(chamber: i64, on: Date, actor: i64, cause: &str, command: Option<i64>) -> laravel::Result<Value> {
    Box::pin(synchronize(chamber, on, actor, cause, command)).await
}

async fn synchronize(chamber: i64, on: Date, actor: i64, cause: &str, command: Option<i64>) -> laravel::Result<Value> {
    let control = load(chamber).await?;
    if deferred().await? {
        return Ok(json!({"chamber_id":chamber,"deferred":true}));
    }
    let assignment = chamber_plans::resolve_at(chamber, None, chamber_plans::instant(on)?).await?;
    let reference = if let Some(lot) = control.reference_lot_id {
        db::query!("SELECT created_on,revision_id FROM effective_lots WHERE id = {lot}")
            .select_one_as::<LotOrigin>()
            .await?
    } else {
        None
    };
    let origin = reference.as_ref().map(|lot| lot.created_on);
    let stage = match (assignment.plan_version_id, origin) {
        (Some(version), Some(origin)) => Some(plan_stages::apply(version, origin, on).await?),
        _ => None,
    };
    let nominal = stage.as_ref().map(|stage| limits(&stage.definition));
    let mut active = control.active_manual_id;
    if let Some(manual) = active {
        let expiry = due(manual, assignment.revision_id, assignment.plan_version_id, on).await?;
        if let Some((date, why)) = expiry {
            end_manual(chamber, manual, date, actor, why, command).await?;
            active = None;
        }
    }
    let applied = match active {
        Some(manual) => {
            db::query!("SELECT limits FROM manual_setpoints WHERE id = {manual}")
                .scalar::<Value>()
                .await?
        }
        None => nominal.clone(),
    };
    let mode = if active.is_some() {
        "manual"
    } else if control.reference_lot_id.is_none() {
        "empty"
    } else if nominal.is_none() {
        "unassigned"
    } else {
        "automatic"
    };
    let occupants = db::query!(
        "SELECT p.lot_id,l.created_on,l.revision_id,sum(p.quantity)::text AS quantity,
        jsonb_agg(p.id ORDER BY p.id) AS portion_ids FROM lot_portions p JOIN effective_lots l ON l.id=p.lot_id
        WHERE p.chamber_id={chamber} AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)
        GROUP BY p.lot_id,l.created_on,l.revision_id ORDER BY p.lot_id"
    )
    .select_as::<Occupant>()
    .await?;
    let mut participants = Vec::new();
    for occupant in occupants {
        let step = match assignment.plan_version_id {
            Some(version) => Some(plan_stages::apply(version, occupant.created_on, on).await?.definition["id"].clone()),
            None => None,
        };
        participants.push(json!({"lot_id":occupant.lot_id,"revision_id":occupant.revision_id,
            "quantity":occupant.quantity,"portion_ids":occupant.portion_ids,"step_id":step}));
    }
    let state = json!({"mode": mode, "participants":participants,"reference_lot_id": control.reference_lot_id, "reference_created_on": origin,
        "reference_lot_revision_id": reference.as_ref().and_then(|lot| lot.revision_id),
        "plan_revision_id": assignment.revision_id, "plan_version_id": assignment.plan_version_id,
        "step_id": stage.as_ref().map(|s| &s.definition["id"]), "nominal": nominal, "applied": applied,
        "active_manual_id": active, "next_stage_on": stage.as_ref().and_then(|s| s.next_stage_on)});
    let mut revision = control.revision;
    let has_production = control.snapshot.is_some() || control.reference_lot_id.is_some();
    if has_production && control.snapshot.as_ref() != Some(&state) {
        revision += 1;
        let now = laravel::now();
        db::query!(
            "UPDATE chamber_controls SET revision = {revision}, snapshot = {state} WHERE chamber_id = {chamber}"
        )
        .update()
        .await?;
        let participants = db::query!(
            "SELECT count(DISTINCT p.lot_id)::integer FROM lot_portions p WHERE p.chamber_id = {chamber}
            AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id)"
        )
        .scalar::<i32>()
        .await?
        .or_abort(500)?;
        let history = db::query!("INSERT INTO chamber_setpoint_history(chamber_id, revision, effective_on, recorded_at, actor_id, cause, command_id, snapshot, participant_count)
            VALUES ({chamber}, {revision}, {on}, {now}, {actor}, {cause}, {command}, {state}, {participants}) RETURNING id").insert_returning_id().await?.or_abort(500)?;
        db::query!(
            "INSERT INTO chamber_setpoint_lots(history_id, lot_id, quantity,lot_revision_id)
            SELECT {history}, p.lot_id, sum(p.quantity),l.revision_id FROM lot_portions p JOIN effective_lots l ON l.id = p.lot_id WHERE p.chamber_id = {chamber}
                AND NOT EXISTS(SELECT 1 FROM portion_consumptions c WHERE c.portion_id = p.id) GROUP BY p.lot_id,l.revision_id"
        )
        .insert()
        .await?;
        super::setpoint_incidents::sync(chamber, history, on, actor, command, &state).await?;
    }
    Ok(json!({"chamber_id": chamber, "revision": revision, "on": on, "state": state}))
}

pub(crate) async fn deferred() -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT COALESCE(current_setting('consignas.defer_control',true),'off')='on'")
            .scalar::<bool>()
            .await?
            .unwrap_or(false),
    )
}

async fn due(
    manual: i64,
    revision: Option<i64>,
    version: Option<i64>,
    on: Date,
) -> laravel::Result<Option<(Date, &'static str)>> {
    let row = db::query!(
        "SELECT m.starts_on,m.plan_version_id,
        CASE WHEN h.id IS NULL THEN m.next_stage_on ELSE (h.snapshot->>'next_stage_on')::date END AS next_stage_on
        FROM manual_setpoints m LEFT JOIN LATERAL (SELECT id,snapshot FROM chamber_setpoint_history
            WHERE chamber_id = m.chamber_id AND effective_on <= {on} AND (snapshot->>'active_manual_id')::bigint = m.id
            ORDER BY revision DESC LIMIT 1) h ON true WHERE m.id = {manual}"
    )
    .select_one_as::<ManualTiming>()
    .await?
    .or_abort(500)?;
    let change = db::query!(
        "WITH boundaries AS (
            SELECT {row.starts_on}::date AS date UNION
            SELECT starts_on FROM chamber_plan_intervals WHERE revision_id = {revision} AND starts_on > {row.starts_on} UNION
            SELECT ends_on FROM chamber_plan_intervals WHERE revision_id = {revision} AND ends_on > {row.starts_on}
         ) SELECT min(date) FROM boundaries b WHERE date <= {on} AND (
            SELECT plan_version_id FROM chamber_plan_intervals WHERE revision_id = {revision}
                 AND starts_on <= b.date AND (ends_on IS NULL OR b.date < ends_on) ORDER BY starts_at DESC LIMIT 1
         ) IS DISTINCT FROM {row.plan_version_id}"
    ).scalar::<Option<Date>>().await?.flatten();
    let change = change.or_else(|| (version != Some(row.plan_version_id)).then_some(on));
    let stage = row.next_stage_on.filter(|date| *date <= on);
    Ok(match (change, stage) {
        (Some(change), Some(stage)) if stage < change => Some((stage, "stage_changed")),
        (Some(change), _) => Some((change, "plan_changed")),
        (None, Some(stage)) => Some((stage, "stage_changed")),
        _ => None,
    })
}

pub async fn end_manual(
    chamber: i64,
    manual: i64,
    on: Date,
    actor: i64,
    cause: &str,
    command: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!(
        "INSERT INTO manual_setpoint_endings(manual_id, effective_on, recorded_at, actor_id, cause, command_id)
        VALUES ({manual}, {on}, {now}, {actor}, {cause}, {command})"
    )
    .insert()
    .await?;
    db::query!("UPDATE chamber_controls SET active_manual_id = NULL WHERE chamber_id = {chamber}")
        .update()
        .await?;
    Ok(())
}

pub fn limits(step: &Value) -> Value {
    json!({"temperature_min": step["temperature_min"], "temperature_max": step["temperature_max"],
        "humidity_min": step["humidity_min"], "humidity_max": step["humidity_max"]})
}

pub async fn system_actor() -> laravel::Result<i64> {
    db::query!("SELECT id FROM actors WHERE kind = 'system' AND label = 'Production scheduling' ORDER BY id LIMIT 1")
        .scalar::<i64>()
        .await?
        .or_abort(500)
}

pub async fn refresh_all() -> laravel::Result<usize> {
    let chambers =
        db::query!("SELECT chamber_id FROM chamber_controls WHERE reference_lot_id IS NOT NULL ORDER BY chamber_id")
            .select_as::<i64>()
            .await?;
    for chamber in &chambers {
        current(*chamber).await?;
    }
    Ok(chambers.len())
}

#[derive(db::FromRow)]
struct ManualTiming {
    starts_on: Date,
    next_stage_on: Option<Date>,
    plan_version_id: i64,
}

#[derive(db::FromRow)]
struct LotOrigin {
    created_on: Date,
    revision_id: Option<i64>,
}

#[derive(db::FromRow)]
struct Occupant {
    lot_id: i64,
    created_on: Date,
    revision_id: Option<i64>,
    quantity: String,
    #[db(json)]
    portion_ids: Vec<i64>,
}
