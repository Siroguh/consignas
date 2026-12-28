use laravel::{db, prelude::*, time::Timestamp, validation::invalid};
use serde_json::{Value, json};

use super::{
    chamber_control::{self as control, Change, Control, Occupant},
    plan_stages, production_commands, setpoint_incidents,
};

pub(super) enum Operation {
    Apply {
        manual: i64,
        limits: Value,
        end: Option<Timestamp>,
    },
    Withdraw(i64),
    Confirm,
}

pub(super) struct Context {
    pub at: Timestamp,
    pub state: Value,
    next: Option<Timestamp>,
}

pub(super) async fn start(chamber: i64, at: Timestamp, previous: Option<i64>) -> laravel::Result<Context> {
    let point = context(chamber, at, previous).await?;
    let day = at.in_tz(plan_stages::TIMEZONE)?.date();
    if point.state["mode"] != "empty" || day == production_commands::today()? {
        return Ok(point);
    }
    let arrival = db::query!(
        "SELECT h.effective_at FROM chamber_setpoint_history h
        JOIN effective_lots l ON l.command_id=h.command_id AND l.created_on=h.effective_on
        JOIN effective_portion_stays p ON p.lot_id=l.id AND p.chamber_id=h.chamber_id
        WHERE h.chamber_id={chamber} AND h.cause='lot_received' AND h.effective_on={day}
            AND p.starts_on={day} AND (p.ends_on IS NULL OR p.ends_on>{day}) ORDER BY h.effective_at LIMIT 1"
    )
    .scalar::<Timestamp>()
    .await?;
    match arrival {
        Some(t) => context(chamber, t, None).await,
        None => Ok(point),
    }
}

pub(super) async fn context(chamber: i64, at: Timestamp, previous: Option<i64>) -> laravel::Result<Context> {
    let day = at.in_tz(plan_stages::TIMEZONE)?.date();
    let occupants = db::query!("SELECT p.lot_id,l.created_on,l.revision_id,sum(p.quantity)::text AS quantity,
        jsonb_agg(p.id ORDER BY p.id) AS portion_ids FROM effective_portion_stays p JOIN effective_lots l ON l.id=p.lot_id
        JOIN chambers c ON c.id=p.chamber_id AND c.kind<>'terminal'
        WHERE p.chamber_id={chamber} AND p.starts_on<={day} AND (p.ends_on IS NULL OR {day}<p.ends_on)
        AND NOT EXISTS (SELECT 1 FROM chamber_setpoint_history h WHERE h.chamber_id={chamber}
            AND h.command_id=l.command_id AND h.cause='lot_received' AND h.effective_on=l.created_on AND h.effective_at>{at})
        AND NOT EXISTS (SELECT 1 FROM jsonb_array_elements((SELECT gaps FROM lot_history_revisions WHERE lot_id=p.lot_id
            ORDER BY revision DESC LIMIT 1)) g WHERE (g->>'from')::date<={day} AND {day}<(g->>'to')::date)
        GROUP BY p.lot_id,l.created_on,l.revision_id ORDER BY p.lot_id").select_as::<Occupant>().await?;
    let oldest = occupants.iter().map(|p| p.created_on).min();
    let candidates: Vec<_> = occupants
        .iter()
        .filter(|p| Some(p.created_on) == oldest)
        .map(|p| p.lot_id)
        .collect();
    let reference = match candidates.as_slice() {
        [] => None,
        [only] => Some(*only),
        _ if previous.is_some_and(|id| candidates.contains(&id)) => previous,
        _ => {
            // A day has no movement times. Retain the recorded choice among tied lots.
            let chosen = db::query!(
                "SELECT (h.snapshot->>'reference_lot_id')::bigint FROM effective_setpoint_history h
                LEFT JOIN production_commands c ON c.id=h.command_id AND c.kind IN ('move','distribute')
                WHERE h.chamber_id={chamber} AND COALESCE(c.occurred_on,h.effective_on)<={day}
                AND h.snapshot->>'reference_lot_id' IS NOT NULL
                ORDER BY COALESCE(c.occurred_on,h.effective_on) DESC,h.effective_at DESC,h.revision DESC LIMIT 1"
            )
            .scalar::<i64>()
            .await?;
            Some(chosen.filter(|id| candidates.contains(id)).or_abort(409)?)
        }
    };
    let assignment = control::historical_assignment(chamber, at).await?;
    let (state, next) = control::nominal_state(day, &assignment, reference, &occupants).await?;
    Ok(Context { at, state, next })
}

async fn boundaries(chamber: i64, from: Timestamp) -> laravel::Result<Vec<Timestamp>> {
    let timezone = plan_stages::TIMEZONE;
    // Keep original receipt times even after earlier reconstructions supersede the snapshots.
    db::query!("WITH stays AS (SELECT lot_id,starts_on,ends_on FROM effective_portion_stays WHERE chamber_id={chamber}),
        gaps AS (SELECT jsonb_array_elements(gaps) AS g FROM (SELECT DISTINCT ON (lot_id) gaps FROM lot_history_revisions
            WHERE lot_id IN (SELECT lot_id FROM stays) ORDER BY lot_id,revision DESC) latest),
        dates AS (SELECT starts_on AS d FROM stays UNION SELECT ends_on FROM stays UNION SELECT (g->>'from')::date FROM gaps
            UNION SELECT (g->>'to')::date FROM gaps),
        instants AS (SELECT d::timestamp AT TIME ZONE {timezone} AS t FROM dates
            UNION SELECT h.effective_at FROM chamber_setpoint_history h JOIN effective_lots l ON l.command_id=h.command_id
            WHERE h.chamber_id={chamber} AND h.cause='lot_received' AND h.effective_on=l.created_on)
        SELECT t FROM instants WHERE t>{from} ORDER BY t DESC").select_as::<Timestamp>().await
}

#[derive(db::FromRow)]
struct Prior {
    id: i64,
    starts_at: Timestamp,
    ending_command: Option<i64>,
}

pub(super) async fn record(
    change: Change,
    current: Control,
    start: Context,
    operation: Operation,
) -> laravel::Result<Value> {
    let Change {
        chamber,
        actor,
        command,
    } = change;
    let from = start.at;
    let now = laravel::now().timestamp();
    let today = production_commands::today()?;
    let (new, requested_end) = match &operation {
        Operation::Apply { manual, end, .. } => (Some(*manual), *end),
        Operation::Withdraw(_) | Operation::Confirm => (None, None),
    };
    let prior = db::query!(
        "SELECT m.id,m.starts_at,e.command_id AS ending_command FROM manual_setpoints m LEFT JOIN effective_manual_endings e ON e.manual_id=m.id
        WHERE m.chamber_id={chamber} AND m.id IS DISTINCT FROM {new}::bigint AND m.starts_at<={from}
        AND (e.effective_at IS NULL OR e.effective_at>{from}) ORDER BY m.starts_at DESC,m.id DESC LIMIT 1"
    )
    .select_one_as::<Prior>()
    .await?;
    if let Operation::Withdraw(id) = operation
        && prior.as_ref().is_none_or(|p| p.id != id || p.starts_at >= from)
    {
        invalid!(ends_on => "La consigna indicada no estaba vigente en esa fecha.");
    }
    if let Some(p) = &prior {
        control::record_ending(
            p.id,
            from,
            actor,
            if new.is_some() { "replaced" } else { "withdrawn" },
            command,
        )
        .await?;
    }
    let corrected = match operation {
        Operation::Withdraw(_) => prior.as_ref().and_then(|p| p.ending_command),
        _ => None,
    };
    // A later independent decision is a hard boundary, even if its limits match the new ones.
    let replacement = db::query!(
        "SELECT h.effective_at,CASE WHEN m.id IS NOT NULL THEN 'manual_applied'
            WHEN h.snapshot->>'mode'='empty' THEN 'empty' ELSE h.cause END
        FROM effective_setpoint_history h LEFT JOIN manual_setpoints m ON m.chamber_id=h.chamber_id
            AND m.id=(h.snapshot->>'active_manual_id')::bigint AND m.starts_at=h.effective_at
        WHERE h.chamber_id={chamber} AND h.effective_at>{from}
        AND (m.id IS NOT NULL OR (h.snapshot->>'mode'='empty' AND h.cause IN
                ('portion_departed','portion_distributed','automatic_intake_transfer','movement_corrected','lot_corrected','historical_registration'))
            OR h.cause IN ('manual_applied','setpoint_confirmed')
            OR (h.cause IN ('manual_withdrawn','withdrawn') AND ({corrected}::bigint IS NULL OR h.command_id IS DISTINCT FROM {corrected})))
        ORDER BY h.effective_at,h.revision LIMIT 1"
    )
    .select_one_as::<(Timestamp, String)>()
    .await?;
    let stop = replacement.as_ref().map(|r| r.0);
    let mut boundaries = boundaries(chamber, from).await?;
    let mut points = Vec::new();
    let mut point = start;
    let mut active = new;
    let mut end = matches!(operation, Operation::Withdraw(_)).then_some(from);
    loop {
        let at = point.at;
        let replaced = Some(at) == stop;
        let empty = point.state["reference_lot_id"].is_null()
            || (replaced && replacement.as_ref().is_some_and(|r| r.1 == "empty"));
        let mut cause = if at == from {
            match operation {
                Operation::Apply { .. } => "manual_applied",
                Operation::Withdraw(_) => "manual_withdrawn",
                Operation::Confirm => "setpoint_confirmed",
            }
        } else {
            "synchronized"
        };
        if let Some(id) = active
            && (empty || replaced || Some(at) == requested_end)
        {
            let why = if empty {
                "empty"
            } else if replaced && replacement.as_ref().is_some_and(|r| r.1 == "manual_applied") {
                "replaced"
            } else {
                "withdrawn"
            };
            if requested_end.is_some_and(|date| date > at) {
                invalid!(ends_on => "La consigna ya habría terminado antes de la retirada indicada.");
            }
            control::record_ending(id, at, actor, why, command).await?;
            active = None;
            end = Some(at);
            cause = if empty { "empty" } else { "manual_withdrawn" };
        }
        if replaced {
            break;
        }
        if at == from {
            if let Operation::Apply { manual, limits, .. } = &operation {
                control::override_limits(&mut point.state, *manual, limits, at);
            } else {
                control::confirm(&mut point.state, at);
            }
        } else if Some(at) == requested_end {
            control::confirm(&mut point.state, at);
        } else {
            control::carry(&mut point.state, points.last().map(|(_, _, s)| s), at);
        }
        let reference = point.state["reference_lot_id"].as_i64();
        if points.last().is_none_or(|(_, _, s)| s != &point.state) {
            points.push((at, cause, point.state));
        }
        if boundaries.last() == Some(&at) {
            boundaries.pop();
        }
        // A gap interrupts the adjustment. Rebuild the next known stay from an empty state.
        let next = [
            boundaries.last().copied(),
            point.next.filter(|_| !empty),
            requested_end,
            stop,
        ]
        .into_iter()
        .flatten()
        .filter(|date| *date > at && *date <= now)
        .min();
        let Some(next) = next else { break };
        point = context(chamber, next, reference).await?;
    }
    let until = stop.unwrap_or(now);
    let include_end = stop.is_none();
    db::query!(
        "INSERT INTO setpoint_supersessions(history_id,command_id)
        SELECT id,{command} FROM effective_setpoint_history WHERE chamber_id={chamber} AND effective_at>={from}
         AND (effective_at<{until} OR (effective_at={until} AND {include_end}))"
    )
    .insert()
    .await?;
    let state = if stop.is_some() {
        current.snapshot.or_abort(409)?
    } else {
        points.last().or_abort(409)?.2.clone()
    };
    let mut revision = current.revision;
    for (at, cause, state) in points {
        revision += 1;
        change.record(revision, at, cause, &state).await?;
    }
    let manual = state["active_manual_id"].as_i64();
    let last = requested_end.unwrap_or(from).in_tz(plan_stages::TIMEZONE)?.date();
    db::query!(
        "UPDATE chamber_controls SET revision={revision},snapshot={state},active_manual_id={manual},
        last_operation_on=GREATEST(last_operation_on,{last}) WHERE chamber_id={chamber}"
    )
    .update()
    .await?;
    setpoint_incidents::reconcile(chamber, actor, command.or_abort(500)?).await?;
    Ok(
        json!({"chamber_id":chamber,"revision":revision,"on":today,"state":state,"effective_at":from,"manual_id":new.or(prior.map(|p|p.id)),"ended_at":end}),
    )
}
