use super::operations::Operation;
use laravel::{db, prelude::*};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub async fn load(op: &Operation, params: &BTreeMap<String, String>) -> laravel::Result<Value> {
    let id = params
        .iter()
        .find(|(k, _)| k.as_str() != "action")
        .and_then(|(_, v)| v.parse::<i64>().ok())
        .unwrap_or(0);
    if id == 0 {
        return Ok(json!({}));
    }
    let values = match op.schema {
        "registration" | "registration_publication" => {
            let saved=crate::actions::lot_registrations::show(id).await?;
            Some(json!({"document":saved["content"],"expected_revision":saved["revision"],"published":!saved["lot_id"].is_null()}))
        },
        "history_knowledge" => {
            let knowledge=crate::actions::lot_history::show(id).await?;
            Some(json!({"expected_revision":knowledge["revision"],"gaps":knowledge["gaps"]}))
        },
        "chamber_edit" | "chamber_revision" => db::query!("SELECT jsonb_build_object('name',name,'expected_revision',catalogue_revision) FROM chambers WHERE id={id}").scalar().await?,
        "sensor_edit" | "revision" => db::query!("SELECT jsonb_build_object('name',name,'expected_revision',COALESCE((SELECT max(revision) FROM sensor_changes WHERE sensor_id=s.id),0)) FROM sensors s WHERE id={id}").scalar().await?,
        "lot_revision" | "lot_edit" => db::query!("SELECT to_jsonb(l) || jsonb_build_object('expected_revision',l.revision,'expected_route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id={id})+(SELECT count(*) FROM lot_revisions WHERE lot_id={id})) FROM effective_lots l WHERE id={id}").scalar().await?,
        "lot_intake" => Some(db::query!("SELECT to_jsonb(i) || jsonb_build_object('expected_revision',i.revision,'expected_route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id={id})+(SELECT count(*) FROM lot_revisions WHERE lot_id={id})) FROM effective_lot_intakes i WHERE lot_id={id}").scalar::<Value>().await?.or_abort(404)?),
        "movement_revision" | "movement_edit" => db::query!("SELECT to_jsonb(m) || jsonb_build_object('expected_revision',m.revision,'quantity',m.quantity::text,'expected_route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id=m.lot_id)+(SELECT count(*) FROM lot_revisions WHERE lot_id=m.lot_id)) FROM effective_movements m WHERE movement_id={id}").scalar().await?,
        "movement" => db::query!("SELECT jsonb_build_object('lot_id',lot_id,'quantity',quantity::text) FROM lot_portions WHERE id={id}").scalar().await?,
        "version" | "plan_edit" | "version_edit" => {
            let requested=params.get("revision").and_then(|v|v.parse::<i32>().ok());
            let version = db::query!("SELECT id FROM plan_versions WHERE plan_id={id} AND ({requested}::integer IS NULL OR revision={requested}) AND published_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar::<i64>().await?;
            if let Some(version) = version {
                let mut value=crate::actions::plans::snapshot(id,version).await?;
                value["expected_revision"]=value["revision"].clone();
                value["expected_edit_revision"]=value["edit_revision"].clone();
                value["expected_editable"]=value["editable"].clone();
                Some(value)
            } else {None}
        }
        "calendar" => {
            let revision = db::query!("SELECT revision FROM chamber_plan_revisions WHERE chamber_id={id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar::<i32>().await?;
            if let Some(revision) = revision {
                let mut value = crate::actions::chamber_plans::snapshot(id,revision).await?;
                value["expected_revision"] = json!(revision);
                Some(value)
            } else {None}
        }
        "mapping" => db::query!("SELECT jsonb_build_object('expected_revision',m.revision,'intervals',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY starts_at,id) FROM sensor_mapping_intervals i WHERE revision_id=m.id),'[]'::jsonb)) FROM sensor_mapping_revisions m WHERE sensor_id={id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar().await?,
        "incident_edit" | "management" if op.method == "patch" => db::query!("SELECT to_jsonb(r) || jsonb_build_object('_revision',r.revision) FROM incident_revisions r WHERE incident_id={id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar().await?,
        "action" if op.method == "patch" => {
            let action = params.get("action").cloned().or_abort(404)?;
            db::query!("SELECT jsonb_build_object('description',description,'_revision',revision) FROM incident_action_revisions WHERE incident_id={id} AND action_id={action}::uuid ORDER BY revision DESC LIMIT 1").scalar().await?
        }
        "observation" => db::query!("SELECT jsonb_build_object('expected_revision',revision,'interpretation',to_jsonb(o) || jsonb_build_object('numeric_value',numeric_value::text)) FROM observation_versions o WHERE variant_id={id} ORDER BY revision DESC LIMIT 1").scalar().await?,
        "manual" | "withdrawal" => {
            let current = crate::actions::chamber_control::current(id).await?;
            Some(json!({"expected_revision":current["revision"],"limits":current["state"]["applied"],"manual_id":current["state"]["active_manual_id"]}))
        }
        _ => None,
    };
    let mut values = values.unwrap_or_else(|| json!({}));
    if matches!(
        op.schema,
        "lot_revision" | "lot_edit" | "movement_revision" | "movement_edit" | "movement"
    ) {
        let lot = if matches!(op.schema, "lot_revision" | "lot_edit") {
            id
        } else {
            values["lot_id"].as_i64().or_abort(404)?
        };
        if let Some(intake) = crate::actions::lot_intakes::snapshot(lot).await? {
            values["managed_intake"] = json!(true);
            values["initial_stay_pending"] = json!(op.schema == "movement" && intake["status"] == "pending");
            values["managed_transition"] =
                json!(matches!(op.schema, "movement_revision" | "movement_edit") && intake["movement_id"] == id);
        }
    }
    Ok(values)
}
