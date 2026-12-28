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
        "SELECT starts_at FROM setpoint_stays WHERE chamber_id={chamber} AND starts_on={day}
            AND starts_at>{at} AND (ends_at IS NULL OR ends_at>starts_at) ORDER BY starts_at LIMIT 1"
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
    let occupants = db::query!(
        "SELECT p.lot_id,l.created_on,l.revision_id,sum(p.quantity)::text AS quantity,
        jsonb_agg(p.id ORDER BY p.id) AS portion_ids FROM setpoint_stays p JOIN effective_lots l ON l.id=p.lot_id
        JOIN chambers c ON c.id=p.chamber_id AND c.kind<>'terminal'
        WHERE p.chamber_id={chamber} AND p.starts_at<={at} AND (p.ends_at IS NULL OR {at}<p.ends_at)
        AND NOT EXISTS (SELECT 1 FROM jsonb_array_elements((SELECT gaps FROM lot_history_revisions WHERE lot_id=p.lot_id
            ORDER BY revision DESC LIMIT 1)) g WHERE (g->>'from')::date<={day} AND {day}<(g->>'to')::date)
        GROUP BY p.lot_id,l.created_on,l.revision_id ORDER BY p.lot_id"
    )
    .select_as::<Occupant>()
    .await?;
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
            // Retain the recorded choice among tied lots.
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
    db::query!("WITH stays AS (SELECT lot_id,starts_at,ends_at FROM setpoint_stays WHERE chamber_id={chamber}),
        gaps AS (SELECT jsonb_array_elements(gaps) AS g FROM (SELECT DISTINCT ON (lot_id) gaps FROM lot_history_revisions
            WHERE lot_id IN (SELECT lot_id FROM stays) ORDER BY lot_id,revision DESC) latest),
        instants AS (SELECT starts_at AS t FROM stays UNION SELECT ends_at FROM stays
            UNION SELECT (g->>'from')::timestamp AT TIME ZONE {timezone} FROM gaps
            UNION SELECT (g->>'to')::timestamp AT TIME ZONE {timezone} FROM gaps)
        SELECT t FROM instants WHERE t>{from} ORDER BY t DESC").select_as::<Timestamp>().await
}

#[derive(db::FromRow)]
struct Prior {
    id: i64,
    starts_at: Timestamp,
    #[db(json)]
    limits: Value,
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
        "SELECT m.id,m.starts_at,m.limits,e.command_id AS ending_command FROM manual_setpoints m LEFT JOIN effective_manual_endings e ON e.manual_id=m.id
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
            OR (h.cause IN ('manual_withdrawn','withdrawn') AND h.snapshot->>'withdrawn_manual_id' IS NULL
                AND ({corrected}::bigint IS NULL OR h.command_id IS DISTINCT FROM {corrected})))
        ORDER BY h.effective_at,h.revision LIMIT 1"
    )
    .select_one_as::<(Timestamp, String)>()
    .await?;
    let stop = replacement.as_ref().map(|r| r.0);
    // A later withdrawal ends a backfilled override, but supplies no new physical limits.
    let withdrawal = if new.is_some() {
        db::query!(
            "SELECT effective_at FROM effective_setpoint_history WHERE chamber_id={chamber}
            AND effective_at>{from} AND cause='manual_withdrawn' AND snapshot->>'withdrawn_manual_id' IS NOT NULL
            AND ({stop}::timestamptz IS NULL OR effective_at<{stop}) ORDER BY effective_at LIMIT 1"
        )
        .scalar::<Timestamp>()
        .await?
    } else {
        None
    };
    let withdraw_at = requested_end.into_iter().chain(withdrawal).min();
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
            && (empty || replaced || Some(at) == withdraw_at)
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
        match &operation {
            Operation::Apply { manual, limits, .. } if at == from => {
                control::override_limits(&mut point.state, *manual, limits, at);
            }
            Operation::Apply { manual, limits, .. } if cause == "manual_withdrawn" => {
                control::withdraw(&mut point.state, *manual, limits, json!(from), at);
            }
            Operation::Withdraw(id) if at == from => {
                let prior = prior.as_ref().or_abort(409)?;
                control::withdraw(&mut point.state, *id, &prior.limits, json!(prior.starts_at), at);
            }
            Operation::Confirm if at == from => control::confirm(&mut point.state, at),
            _ => control::carry(&mut point.state, points.last().map(|(_, _, s)| s), at),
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
            withdraw_at,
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
