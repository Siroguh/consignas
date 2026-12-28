use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde_json::{Value, json};

use super::{chamber_plans, lot_intakes, plan_stages, production_commands};

pub(super) fn salting_limits() -> Value {
    json!({"temperature_min":"1","temperature_max":"3","humidity_min":"80","humidity_max":"100"})
}

pub(super) async fn lock_adjustable(chamber: i64) -> laravel::Result<()> {
    if chamber == lot_intakes::initial_chamber().await? {
        laravel::validation::invalid!(chamber => "La cámara 102 de salado tiene consigna fija.");
    }
    lock(chamber).await
}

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
        let mut result = sync(
            chamber,
            production_commands::today()?,
            system_actor().await?,
            "synchronized",
            None,
        )
        .await?;
        let outside = db::query!("SELECT EXISTS(SELECT 1 FROM incidents i
            JOIN LATERAL (SELECT fact_status FROM incident_revisions WHERE incident_id=i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            WHERE i.chamber_id={chamber} AND i.category IN ('manual_setpoint','setpoint_mismatch') AND r.fact_status='active')")
            .scalar::<bool>().await?.or_abort(500)?;
        result["outside_plan"] = json!(outside);
        Ok(result)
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
    if assignment.fixed
        && let Some(manual) = control.active_manual_id
    {
        end_at(chamber, manual, now, system_actor().await?, "plan_changed", None).await?;
    }
    let mut boundary = control
        .snapshot
        .as_ref()
        .filter(|_| command.is_none() && !assignment.fixed)
        .and_then(|s| s["next_stage_on"].as_str())
        .map(|day| plan_stages::midnight(day.parse()?))
        .transpose()?;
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
    let mut restored_start = false;
    // Older manual snapshots keep the effective timestamp only on the intervention.
    if let Some(snapshot) = previous.as_mut()
        && snapshot["applied_at"].is_null()
        && let Some(id) = snapshot["active_manual_id"].as_i64()
    {
        let start = db::query!("SELECT starts_at FROM manual_setpoints WHERE id={id} AND chamber_id={chamber}")
            .scalar::<Timestamp>()
            .await?
            .or_abort(500)?;
        snapshot["applied_at"] = json!(start);
        restored_start = true;
    }
    // A delayed refresh may cross more than one stage or plan publication.
    while let Some(at) = boundary.filter(|at| *at < now) {
        let day = at.in_tz(plan_stages::TIMEZONE)?.date();
        let then = historical_assignment(chamber, at).await?;
        let (mut snapshot, next) = nominal_state(day, &then, control.reference_lot_id, &occupants).await?;
        carry(&mut snapshot, previous.as_ref(), at);
        if previous.as_ref() != Some(&snapshot) {
            revision += 1;
            change.record_live(revision, at, "stage_changed", &snapshot).await?;
            previous = Some(snapshot);
        }
        boundary = next;
    }
    let mut state = nominal_state(on, &assignment, control.reference_lot_id, &occupants)
        .await?
        .0;
    if cause == "manual_withdrawn" {
        let prior = previous.as_ref().or_abort(409)?;
        withdraw(
            &mut state,
            prior["active_manual_id"].as_i64().or_abort(409)?,
            &prior["applied"],
            prior["applied_at"].clone(),
            now,
        );
    } else if cause == "setpoint_confirmed" {
        confirm(&mut state, now);
    } else if cause == "manual_applied" {
        let manual = control.active_manual_id.or_abort(500)?;
        let limits = db::query!("SELECT limits FROM manual_setpoints WHERE id = {manual}")
            .scalar::<Value>()
            .await?
            .or_abort(500)?;
        override_limits(&mut state, manual, &limits, now);
    } else {
        carry(&mut state, previous.as_ref(), now);
    }
    let has_production = previous.is_some() || control.reference_lot_id.is_some();
    if has_production && (previous.as_ref() != Some(&state) || (restored_start && revision == control.revision)) {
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

pub(super) fn override_limits(state: &mut Value, manual: i64, limits: &Value, at: Timestamp) {
    state["mode"] = json!("manual");
    state["active_manual_id"] = json!(manual);
    state["applied"] = limits.clone();
    state["applied_at"] = json!(at);
}

pub(super) fn withdraw(state: &mut Value, manual: i64, limits: &Value, applied_at: Value, at: Timestamp) {
    if state["reference_lot_id"].is_null() {
        return;
    }
    // Ending the manual override does not change the last physical setting.
    state["withdrawn_manual_id"] = json!(manual);
    state["applied"] = limits.clone();
    state["applied_at"] = applied_at;
    if state["nominal"].is_object() {
        state["pending_since"] = json!(at);
    }
}

pub(super) fn confirm(state: &mut Value, at: Timestamp) {
    if state["nominal"].is_object() {
        state["mode"] = json!("confirmed");
        state["applied"] = state["nominal"].clone();
        state["applied_at"] = json!(at);
    }
}

pub(super) fn same_limits(a: &Value, b: &Value) -> bool {
    ["temperature_min", "temperature_max", "humidity_min", "humidity_max"]
        .iter()
        .all(|&key| {
            let value = |limits: &Value| limits[key].as_str()?.parse::<Decimal>().ok();
            matches!((value(a),value(b)),(Some(left),Some(right)) if left==right)
        })
}

pub(super) fn carry(state: &mut Value, previous: Option<&Value>, at: Timestamp) {
    if matches!(state["mode"].as_str(), Some("empty" | "fixed")) {
        return;
    }
    let prior = previous.unwrap_or(&Value::Null);
    for key in ["applied", "active_manual_id", "applied_at"] {
        state[key] = prior[key].clone();
    }
    if let Some(id) = prior.get("withdrawn_manual_id") {
        state["withdrawn_manual_id"] = id.clone();
    }
    if state["nominal"].is_null() {
        return;
    }
    let manual = state["active_manual_id"].is_number();
    if manual {
        state["mode"] = json!("manual");
    }
    if state["withdrawn_manual_id"].is_null()
        && same_limits(&state["applied"], &state["nominal"])
        && (manual || state["applied_at"].is_string())
    {
        if !manual {
            state["mode"] = json!("confirmed");
        }
        return;
    }
    if same_limits(&prior["nominal"], &state["nominal"]) {
        if manual && prior["pending_since"].is_null() {
            return;
        }
        if !prior["pending_since"].is_null() {
            state["pending_since"] = prior["pending_since"].clone();
            return;
        }
    }
    state["pending_since"] = json!(at);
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
            Some(version) => Some(assignment.stage(version, occupant.created_on, on).await?),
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
        "pending"
    };
    let mut state = json!({"mode": mode, "participants":participants,"reference_lot_id": reference, "reference_created_on": origin,
        "reference_lot_revision_id": lot_revision,
        "plan_revision_id": assignment.revision_id, "plan_version_id": assignment.plan_version_id,
        "step_id": stage.as_ref().map(|s| &s.definition["id"]), "nominal": nominal, "applied": null, "applied_at":null,
        "active_manual_id": null, "next_stage_on": stage.as_ref().and_then(|s| s.next_stage_on)});
    if assignment.fixed && reference.is_some() {
        state["mode"] = json!("fixed");
        state["nominal"] = salting_limits();
        state["applied"] = state["nominal"].clone();
    }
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
pub(super) struct Occupant {
    pub lot_id: i64,
    pub created_on: Date,
    revision_id: Option<i64>,
    quantity: String,
    #[db(json)]
    portion_ids: Vec<i64>,
}
