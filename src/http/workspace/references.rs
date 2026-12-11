use laravel::db;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn resource(key: &str) -> Option<&'static str> {
    Some(match key {
        "lot_id" | "reference_lot_id" | "next_reference_lot_id" | "published_lot_id" => "lots",
        "chamber_id" | "destination_id" | "origin_chamber_id" | "source_chamber_id" | "initial_destination_id" => {
            "chambers"
        }
        "sensor_id" => "sensors",
        "source_id" => "sources",
        "plan_id" | "source_plan_id" => "plans",
        "actor_id" | "responsible_actor_id" | "updated_by" => "actors",
        "incident_id" => "incidents",
        "plan_version_id" => "plan_versions",
        "step_id" => "plan_steps",
        "portion_id" | "input_portion_id" | "parent_id" => "portions",
        "movement_id" => "movements",
        "registration_id" => "lot-registrations",
        _ => return None,
    })
}

pub fn reference(key: &str, value: &Value) -> Option<Value> {
    Some(json!({"resource":resource(key)?,"id":value.as_i64()?}))
}

pub async fn resolve(content: &mut Value) -> laravel::Result<()> {
    let mut requested = BTreeMap::<String, BTreeSet<i64>>::new();
    collect(content, &mut requested);
    let mut names = BTreeMap::new();
    for (resource, ids) in requested {
        let ids: Vec<_> = ids.into_iter().collect();
        for row in lookup(&resource, &ids).await? {
            if let Some(id) = row["id"].as_i64() {
                names.insert((resource.clone(), id), row);
            }
        }
    }
    apply(content, &names);
    Ok(())
}

fn collect(node: &Value, requested: &mut BTreeMap<String, BTreeSet<i64>>) {
    if let (Some(resource), Some(id)) = (node["reference"]["resource"].as_str(), node["reference"]["id"].as_i64()) {
        requested.entry(resource.into()).or_default().insert(id);
    }
    match node {
        Value::Array(values) => values.iter().for_each(|v| collect(v, requested)),
        Value::Object(object) => object.values().for_each(|v| collect(v, requested)),
        _ => {}
    }
}

fn apply(node: &mut Value, names: &BTreeMap<(String, i64), Value>) {
    match node {
        Value::Array(values) => values.iter_mut().for_each(|v| apply(v, names)),
        Value::Object(object) => {
            if let Some(reference) = object.remove("reference")
                && let (Some(resource), Some(id)) = (reference["resource"].as_str(), reference["id"].as_i64())
            {
                if let Some(row) = names.get(&(resource.into(), id)) {
                    object.insert("text".into(), row["label"].clone());
                    if row["href"].is_string() {
                        object.insert("href".into(), row["href"].clone());
                    }
                } else {
                    object.insert("text".into(), json!("Registro no disponible"));
                    object.remove("href");
                }
                object.insert("title".into(), json!(format!("Referencia interna: {id}")));
            }
            object.values_mut().for_each(|v| apply(v, names));
        }
        _ => {}
    }
}

async fn lookup(resource: &str, ids: &[i64]) -> laravel::Result<Vec<Value>> {
    let mut rows: Vec<Value> = match resource {
        "lots" => db::query!("SELECT jsonb_build_object('id',id,'label',code) FROM effective_lots WHERE id IN ({...ids})").select_as().await?,
        "chambers" => db::query!("SELECT jsonb_build_object('id',id,'label',name) FROM chambers WHERE id IN ({...ids})").select_as().await?,
        "sensors" => db::query!("SELECT jsonb_build_object('id',id,'label',name) FROM sensors WHERE id IN ({...ids})").select_as().await?,
        "sources" => db::query!("SELECT jsonb_build_object('id',id,'label',name) FROM sources WHERE id IN ({...ids})").select_as().await?,
        "plans" => db::query!("SELECT jsonb_build_object('id',id,'label',name) FROM plans WHERE id IN ({...ids})").select_as().await?,
        "actors" => db::query!("SELECT jsonb_build_object('id',id,'label',CASE WHEN kind='system' THEN 'Sistema automático' ELSE label END) FROM actors WHERE id IN ({...ids})").select_as().await?,
        "lot-registrations" => db::query!("SELECT jsonb_build_object('id',r.id,'label',COALESCE(v.content->>'code','Lote pendiente de identificar')) FROM lot_registrations r JOIN LATERAL (SELECT content FROM lot_registration_revisions WHERE registration_id=r.id ORDER BY revision DESC LIMIT 1) v ON true WHERE r.id IN ({...ids})").select_as().await?,
        "incidents" => db::query!("SELECT jsonb_build_object('id',i.id,'label',r.title) FROM incidents i JOIN LATERAL (SELECT title FROM incident_revisions WHERE incident_id=i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true WHERE i.id IN ({...ids})").select_as().await?,
        "plan_versions" => db::query!("SELECT jsonb_build_object('id',v.id,'label',p.name || ' · versión ' || v.revision || ' · ' || v.title,'href','/workspace/plans/' || p.id || '/versions/' || v.revision) FROM plan_versions v JOIN plans p ON p.id=v.plan_id WHERE v.id IN ({...ids})").select_as().await?,
        "plan_steps" => db::query!("SELECT jsonb_build_object('id',id,'label',name) FROM plan_steps WHERE id IN ({...ids})").select_as().await?,
        "portions" => db::query!("SELECT jsonb_build_object('id',p.id,'label',l.code || ' · ' || c.name || ' · ' || p.quantity::text || ' piezas') FROM lot_portions p JOIN effective_lots l ON l.id=p.lot_id JOIN chambers c ON c.id=p.chamber_id WHERE p.id IN ({...ids})").select_as().await?,
        "movements" => db::query!("SELECT jsonb_build_object('id',m.movement_id,'label',l.code || ' · ' || to_char(m.occurred_on,'DD/MM/YYYY') || ' · ' || origin.name || ' → ' || COALESCE(destination.name,'Cancelado')) FROM effective_movements m JOIN effective_lots l ON l.id=m.lot_id JOIN lot_portions p ON p.id=m.input_portion_id JOIN chambers origin ON origin.id=p.chamber_id LEFT JOIN chambers destination ON destination.id=m.destination_id WHERE m.movement_id IN ({...ids})").select_as().await?,
        _ => vec![],
    };
    if resource == "sensors" {
        for row in &mut rows {
            if let Some(name) = row["label"].as_str() {
                row["label"] = json!(super::display::sensor_name(name));
            }
        }
    }
    Ok(rows)
}

pub async fn heading(title: &str, params: &BTreeMap<String, String>) -> laravel::Result<String> {
    for (parameter, resource) in [
        ("lot", "lots"),
        ("chamber", "chambers"),
        ("sensor", "sensors"),
        ("plan", "plans"),
        ("incident", "incidents"),
        ("source", "sources"),
        ("movement", "movements"),
        ("portion", "portions"),
        ("registration", "lot-registrations"),
    ] {
        if let Some(id) = params.get(parameter).and_then(|id| id.parse().ok())
            && let Some(row) = lookup(resource, &[id]).await?.first()
            && let Some(name) = row["label"].as_str()
        {
            return Ok(format!("{title} · {name}"));
        }
    }
    Ok(title.into())
}
