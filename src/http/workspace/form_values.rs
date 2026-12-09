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
        "sensor_edit" => db::query!("SELECT jsonb_build_object('name',name) FROM sensors WHERE id={id}").scalar().await?,
        "lot_revision" => db::query!("SELECT to_jsonb(l) || jsonb_build_object('expected_route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id={id})+(SELECT count(*) FROM lot_revisions WHERE lot_id={id})) FROM effective_lots l WHERE id={id}").scalar().await?,
        "movement_revision" => db::query!("SELECT to_jsonb(m) || jsonb_build_object('quantity',m.quantity::text,'expected_route_revision',(SELECT count(DISTINCT command_id) FROM lot_portions WHERE lot_id=m.lot_id)+(SELECT count(*) FROM lot_revisions WHERE lot_id=m.lot_id)) FROM effective_movements m WHERE movement_id={id}").scalar().await?,
        "movement" => db::query!("SELECT jsonb_build_object('quantity',quantity::text) FROM lot_portions WHERE id={id}").scalar().await?,
        "version" | "plan_edit" | "version_edit" => {
            let requested=params.get("revision").and_then(|v|v.parse::<i32>().ok());
            let version = db::query!("SELECT id FROM plan_versions WHERE plan_id={id} AND ({requested}::integer IS NULL OR revision={requested}) AND published_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar::<i64>().await?;
            if let Some(version) = version {
                let mut value=crate::actions::plans::snapshot(id,version).await?;
                value["expected_edit_revision"]=value["edit_revision"].clone();
                Some(value)
            } else {None}
        }
        "calendar" => {
            let revision = db::query!("SELECT revision FROM chamber_plan_revisions WHERE chamber_id={id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar::<i32>().await?;
            if let Some(revision) = revision { Some(crate::actions::chamber_plans::snapshot(id,revision).await?) } else {None}
        }
        "mapping" => db::query!("SELECT jsonb_build_object('intervals',COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY starts_at,id) FROM sensor_mapping_intervals i WHERE revision_id=m.id),'[]'::jsonb)) FROM sensor_mapping_revisions m WHERE sensor_id={id} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").scalar().await?,
        "incident_edit" | "management" if op.method == "patch" => Some(crate::actions::incidents::show(id).await?["data"].clone()),
        "action" if op.method == "patch" => {
            let action = params.get("action").cloned().or_abort(404)?;
            db::query!("SELECT jsonb_build_object('description',description) FROM incident_action_revisions WHERE incident_id={id} AND action_id={action}::uuid ORDER BY revision DESC LIMIT 1").scalar().await?
        }
        "observation" => db::query!("SELECT jsonb_build_object('interpretation',to_jsonb(o) || jsonb_build_object('numeric_value',numeric_value::text)) FROM observation_versions o WHERE variant_id={id} ORDER BY revision DESC LIMIT 1").scalar().await?,
        "manual" | "withdrawal" => db::query!("SELECT jsonb_build_object('limits',snapshot->'applied','manual_id',active_manual_id) FROM chamber_controls WHERE chamber_id={id}").scalar().await?,
        _ => None,
    };
    Ok(values.unwrap_or_else(|| json!({})))
}
