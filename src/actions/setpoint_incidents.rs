use std::collections::BTreeMap;

use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::Value;

use super::{
    chamber_control,
    incidents::{self, Finding, Snapshot},
    plan_stages,
};

pub async fn sync(
    chamber: i64,
    history: i64,
    on: Date,
    actor: i64,
    command: Option<i64>,
    state: &Value,
) -> laravel::Result<()> {
    let mut desired: BTreeMap<String, Vec<Finding>> = BTreeMap::new();
    let manual = state["active_manual_id"].as_i64();
    let manual_changes_plan = manual.is_some()
        && (outside(&state["applied"], &state["nominal"])? || outside(&state["nominal"], &state["applied"])?);
    if let Some(version) = state["plan_version_id"]
        .as_i64()
        .filter(|_| state["applied"].is_object())
    {
        let portions = db::query!(
            "SELECT p.id, p.lot_id, l.created_on FROM lot_portions p JOIN effective_lots l ON l.id = p.lot_id
            JOIN chambers c ON c.id = p.chamber_id WHERE p.chamber_id = {chamber} AND c.kind <> 'terminal'
            AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id = p.id) ORDER BY l.id,p.id"
        )
        .select_as::<Portion>()
        .await?;
        for portion in portions {
            let stage = plan_stages::resolve(version, portion.created_on, on).await?;
            let natural = chamber_control::limits(&stage.definition);
            if outside(&state["applied"], &natural)? {
                let scope = if manual_changes_plan {
                    format!("manual:{}", manual.or_abort(500)?)
                } else {
                    format!("mismatch:{chamber}:{}", portion.lot_id)
                };
                desired.entry(scope).or_default().push(Finding {
                    lot_id: portion.lot_id,
                    portion_id: portion.id,
                    plan_version_id: version,
                    step_id: stage.definition["id"].as_i64().or_abort(500)?,
                    setpoint_history_id: history,
                    expected_limits: natural,
                    applied_limits: state["applied"].clone(),
                });
            }
        }
    }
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
            db::query!("SELECT effective_on FROM manual_setpoint_endings WHERE manual_id = {manual}")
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
        let category = if is_manual {
            "manual_setpoint"
        } else {
            "setpoint_mismatch"
        };
        let existing = db::query!("SELECT i.id FROM incidents i
            JOIN LATERAL (SELECT fact_status FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true
            WHERE i.scope_key = {scope} AND (r.fact_status IN ('active','unknown') OR i.manual_id IS NOT NULL) ORDER BY i.id DESC LIMIT 1")
            .scalar::<i64>().await?;
        let now = laravel::now();
        let detection = format!("{scope}:{history}");
        let id = match existing {
            Some(id) => { incidents::lock(id).await?; id }
            None => db::query!("INSERT INTO incidents(category,origin,chamber_id,manual_id,detection_key,scope_key,actor_id,recorded_at)
                VALUES ({category},'automatic',{chamber},{manual_id},{detection},{scope},{actor},{now}) RETURNING id")
                .insert_returning_id().await?.or_abort(500)?,
        };
        let previous = incidents::latest(id).await?;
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
            "La cámara sigue la consigna del lote de referencia más antiguo. Esa consigna queda fuera del rango previsto por la edad de este lote."
        };
        let snapshot = Snapshot {
            title: title.into(),
            description: description.into(),
            occurred_on: previous.as_ref().map_or(on, |row| row.snapshot.occurred_on),
            status: previous
                .as_ref()
                .map_or_else(|| "open".into(), |row| row.snapshot.status.clone()),
            fact_status: "active".into(),
            ended_on: None,
            responsible_actor_id: previous.and_then(|row| row.snapshot.responsible_actor_id),
            setpoint_history_id: Some(history),
            deviation_run_id: None,
            deviation_result_position: None,
            recalculation_run_id: None,
            lot_ids: lots,
            findings,
        };
        incidents::append(id, actor, command, &snapshot).await?;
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

#[derive(db::FromRow)]
struct Portion {
    id: i64,
    lot_id: i64,
    created_on: Date,
}
#[derive(db::FromRow)]
struct Active {
    id: i64,
    scope_key: String,
    manual_id: Option<i64>,
}
