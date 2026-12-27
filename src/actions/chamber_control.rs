use laravel::db;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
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
    Box::pin(synchronize(
        chamber,
        on,
        actor,
        cause,
        command,
        laravel::now().timestamp(),
    ))
    .await
}

pub(super) async fn synchronize(
    chamber: i64,
    on: Date,
    actor: i64,
    cause: &str,
    command: Option<i64>,
    now: Timestamp,
) -> laravel::Result<Value> {
    let control = load(chamber).await?;
    if deferred().await? {
        return Ok(json!({"chamber_id":chamber,"deferred":true}));
    }
    let assignment = chamber_plans::resolve_at(chamber, chamber_plans::instant(on)?).await?;
    let mut active = control.active_manual_id;
    let mut expired = None;
    if let Some(manual) = active {
        let expiry = due(manual, &assignment, now).await?;
        if let Some((at, why)) = expiry {
            end_at(chamber, manual, at, actor, why, command).await?;
            expired = Some((at, why));
            active = None;
        }
    } else if command.is_none()
        && let Some(previous) = &control.snapshot
        && previous["mode"] == "automatic"
        && let Some(day) = previous["next_stage_on"].as_str()
    {
        expired = Some((plan_stages::midnight(day.parse()?)?, "stage_changed"));
    }
    let occupants = db::query!(
        "SELECT p.lot_id,l.created_on,l.revision_id,sum(p.quantity)::text AS quantity,
        jsonb_agg(p.id ORDER BY p.id) AS portion_ids FROM lot_portions p JOIN effective_lots l ON l.id=p.lot_id
        WHERE p.chamber_id={chamber} AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)
        GROUP BY p.lot_id,l.created_on,l.revision_id ORDER BY p.lot_id"
    )
    .select_as::<Occupant>()
    .await?;
    let change = Change {
        chamber,
        actor,
        command,
    };
    let mut revision = control.revision;
    let mut previous = control.snapshot;
    // A delayed refresh may cross more than one stage or plan publication.
    while let Some((at, why)) = expired.filter(|(at, _)| *at < now) {
        let day = at.in_tz(plan_stages::TIMEZONE)?.date();
        let then = historical_assignment(chamber, at).await?;
        let (snapshot, next) = nominal_state(day, &then, control.reference_lot_id, &occupants).await?;
        if previous.as_ref() != Some(&snapshot) {
            revision += 1;
            change.record_live(revision, at, why, &snapshot).await?;
            previous = Some(snapshot);
        }
        expired = next.map(|date| (date, "synchronized"));
    }
    let mut state = nominal_state(on, &assignment, control.reference_lot_id, &occupants)
        .await?
        .0;
    if let Some(manual) = active {
        let limits = db::query!("SELECT limits FROM manual_setpoints WHERE id = {manual}")
            .scalar::<Value>()
            .await?
            .or_abort(500)?;
        override_limits(&mut state, manual, &limits);
    }
    let has_production = previous.is_some() || control.reference_lot_id.is_some();
    if has_production && previous.as_ref() != Some(&state) {
        revision += 1;
        change.record_live(revision, now, cause, &state).await?;
    }
    if revision != control.revision {
        db::query!(
            "UPDATE chamber_controls SET revision = {revision}, snapshot = {state} WHERE chamber_id = {chamber}"
        )
        .update()
        .await?;
    }
    Ok(json!({"chamber_id": chamber, "revision": revision, "on": on, "state": state}))
}

pub(super) async fn historical_assignment(chamber: i64, at: Timestamp) -> laravel::Result<chamber_plans::Assignment> {
    let mut assignment = chamber_plans::resolve_at(chamber, at).await?;
    // Later publications copy earlier intervals. Keep the revision which actually governed this step.
    if let Some(version) = assignment.plan_version_id
        && let Some(revision) = db::query!("SELECT r.id FROM chamber_plan_revisions r JOIN chamber_plan_intervals i ON i.revision_id=r.id
            WHERE r.chamber_id={chamber} AND r.sealed_at IS NOT NULL AND r.recorded_at<={at} AND i.plan_version_id={version}
            AND i.starts_at<={at} AND (i.ends_at IS NULL OR i.ends_at>{at}) ORDER BY r.revision DESC LIMIT 1").scalar::<i64>().await? {
        assignment.revision_id=Some(revision);
    }
    Ok(assignment)
}

pub(super) fn override_limits(state: &mut Value, manual: i64, limits: &Value) {
    state["mode"] = json!("manual");
    state["active_manual_id"] = json!(manual);
    state["applied"] = limits.clone();
}

pub(super) async fn nominal_state(
    on: Date,
    assignment: &chamber_plans::Assignment,
    reference: Option<i64>,
    occupants: &[Occupant],
) -> laravel::Result<(Value, Option<Timestamp>)> {
    let mut next = assignment.next_assignment_at;
    let mut stage = None;
    let mut origin = None;
    let mut lot_revision = None;
    let mut participants = Vec::new();
    for occupant in occupants {
        let natural = match assignment.plan_version_id {
            Some(version) => Some(plan_stages::apply(version, occupant.created_on, on).await?),
            None => None,
        };
        if let Some(at) = natural.as_ref().and_then(|s| s.next_stage_at) {
            next = Some(next.map_or(at, |n| n.min(at)));
        }
        let step = natural.as_ref().map(|s| &s.definition["id"]);
        participants.push(json!({"lot_id":occupant.lot_id,"revision_id":occupant.revision_id,
            "quantity":occupant.quantity,"portion_ids":occupant.portion_ids,"step_id":step}));
        if Some(occupant.lot_id) == reference {
            origin = Some(occupant.created_on);
            lot_revision = occupant.revision_id;
            stage = natural;
        }
    }
    let nominal = stage.as_ref().map(|stage| limits(&stage.definition));
    let mode = if reference.is_none() {
        "empty"
    } else if nominal.is_none() {
        "unassigned"
    } else {
        "automatic"
    };
    let state = json!({"mode": mode, "participants":participants,"reference_lot_id": reference, "reference_created_on": origin,
        "reference_lot_revision_id": lot_revision,
        "plan_revision_id": assignment.revision_id, "plan_version_id": assignment.plan_version_id,
        "step_id": stage.as_ref().map(|s| &s.definition["id"]), "nominal": nominal, "applied": nominal,
        "active_manual_id": null, "next_stage_on": stage.as_ref().and_then(|s| s.next_stage_on)});
    Ok((state, next))
}

pub(super) struct Change {
    pub chamber: i64,
    pub actor: i64,
    pub command: Option<i64>,
}

impl Change {
    async fn record_live(&self, revision: i64, at: Timestamp, cause: &str, state: &Value) -> laravel::Result<()> {
        let history = self.record(revision, at, cause, state).await?;
        super::setpoint_incidents::sync(self.chamber, history, self.actor, self.command).await
    }

    pub async fn record(&self, revision: i64, at: Timestamp, cause: &str, state: &Value) -> laravel::Result<i64> {
        let on = at.in_tz(plan_stages::TIMEZONE)?.date();
        let now = laravel::now();
        let lots = &state["participants"];
        let participants = lots.as_array().or_abort(500)?.len() as i32;
        let history = db::query!("INSERT INTO chamber_setpoint_history(chamber_id, revision, effective_on, effective_at, recorded_at, actor_id, cause, command_id, snapshot, participant_count)
            VALUES ({self.chamber}, {revision}, {on}, {at}, {now}, {self.actor}, {cause}, {self.command}, {state}, {participants}) RETURNING id").insert_returning_id().await?.or_abort(500)?;
        db::query!(
            "INSERT INTO chamber_setpoint_lots(history_id, lot_id, quantity,lot_revision_id)
            SELECT {history},lot_id,quantity,revision_id FROM jsonb_to_recordset({lots}::jsonb) AS p(lot_id bigint,quantity numeric,revision_id bigint)"
        )
        .insert()
        .await?;
        Ok(history)
    }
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
    assignment: &chamber_plans::Assignment,
    now: Timestamp,
) -> laravel::Result<Option<(Timestamp, &'static str)>> {
    let row = db::query!(
        "SELECT m.starts_at,m.plan_version_id,
        CASE WHEN h.id IS NULL THEN m.next_stage_on ELSE (h.snapshot->>'next_stage_on')::date END AS next_stage_on
        FROM manual_setpoints m LEFT JOIN LATERAL (SELECT id,snapshot FROM effective_setpoint_history
            WHERE chamber_id = m.chamber_id AND effective_at <= {now} AND (snapshot->>'active_manual_id')::bigint = m.id
            ORDER BY effective_at DESC,revision DESC LIMIT 1) h ON true WHERE m.id = {manual}"
    )
    .select_one_as::<ManualTiming>()
    .await?
    .or_abort(500)?;
    let change = db::query!(
        "WITH boundaries AS (
            SELECT starts_at AS instant FROM chamber_plan_intervals WHERE revision_id = {assignment.revision_id} AND starts_at > {row.starts_at} UNION
            SELECT ends_at FROM chamber_plan_intervals WHERE revision_id = {assignment.revision_id} AND ends_at > {row.starts_at}
         ) SELECT min(instant) FROM boundaries b WHERE instant <= {now} AND (
            SELECT plan_version_id FROM chamber_plan_intervals WHERE revision_id = {assignment.revision_id}
                 AND starts_at <= b.instant AND (ends_at IS NULL OR b.instant < ends_at)
         ) IS DISTINCT FROM {row.plan_version_id}"
    ).scalar::<Option<Timestamp>>().await?.flatten();
    let change = change.or_else(|| (assignment.plan_version_id != Some(row.plan_version_id)).then_some(now));
    let stage = row
        .next_stage_on
        .map(plan_stages::midnight)
        .transpose()?
        .filter(|at| *at <= now);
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
    end_at(chamber, manual, chamber_plans::instant(on)?, actor, cause, command).await
}

pub(super) async fn end_at(
    chamber: i64,
    manual: i64,
    at: Timestamp,
    actor: i64,
    cause: &str,
    command: Option<i64>,
) -> laravel::Result<()> {
    record_ending(manual, at, actor, cause, command).await?;
    db::query!("UPDATE chamber_controls SET active_manual_id = NULL WHERE chamber_id = {chamber}")
        .update()
        .await?;
    Ok(())
}

pub(super) async fn record_ending(
    manual: i64,
    at: Timestamp,
    actor: i64,
    cause: &str,
    command: Option<i64>,
) -> laravel::Result<()> {
    let now = laravel::now();
    let on = at.in_tz(plan_stages::TIMEZONE)?.date();
    db::query!("INSERT INTO manual_setpoint_endings(manual_id, effective_on, effective_at, recorded_at, actor_id, cause, command_id)
        VALUES ({manual}, {on}, {at}, {now}, {actor}, {cause}, {command})").insert().await?;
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
    starts_at: Timestamp,
    next_stage_on: Option<Date>,
    plan_version_id: i64,
}

#[derive(db::FromRow)]
pub(super) struct Occupant {
    pub lot_id: i64,
    pub created_on: Date,
    revision_id: Option<i64>,
    quantity: String,
    #[db(json)]
    portion_ids: Vec<i64>,
}
