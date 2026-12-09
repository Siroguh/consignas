use super::operations::{self, Operation};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn navigation() -> Value {
    json!([
        {"label":"Lotes","href":"/workspace/lots"}, {"label":"Cámaras","href":"/workspace/chambers"},
        {"label":"Planes","href":"/workspace/plans"}, {"label":"Incidencias","href":"/workspace/incidents"},
        {"label":"Sensores","href":"/workspace/sensors"}, {"label":"Captura","href":"/workspace/sources"}
    ])
}

pub fn label(key: &str) -> String {
    match key {
        "data" => "Registros",
        "id" => "Identificador",
        "code" => "Código",
        "name" => "Nombre",
        "title" => "Título",
        "description" => "Descripción",
        "created_on" => "Fecha de origen",
        "occurred_on" => "Fecha del hecho",
        "created_at" => "Creado el",
        "recorded_at" => "Registrado el",
        "received_at" => "Recibido el",
        "observed_at" => "Observado el",
        "archived_at" => "Archivado el",
        "quantity" => "Piezas",
        "initial_quantity" => "Piezas de entrada",
        "unfinished_quantity" => "Piezas sin finalizar",
        "finished" => "Finalizado",
        "unit" => "Unidad",
        "status" => "Estado",
        "fact_status" => "Estado del hecho",
        "reason" => "Motivo",
        "revision" => "Revisión",
        "lot_id" => "Lote",
        "chamber_id" => "Cámara",
        "sensor_id" => "Sensor",
        "source_id" => "Fuente",
        "plan_id" => "Plan",
        "entity_key" => "Entidad",
        "metric" => "Magnitud",
        "kind" => "Tipo",
        "origin" => "Origen",
        "category" => "Categoría",
        "temperature_min" => "Temperatura mínima (°C)",
        "temperature_max" => "Temperatura máxima (°C)",
        "humidity_min" => "Humedad mínima (%)",
        "humidity_max" => "Humedad máxima (%)",
        "duration_days" => "Duración (días)",
        "steps" => "Etapas",
        "rules" => "Reglas",
        "limits" => "Límites",
        "intervals" => "Periodos",
        "starts_on" => "Desde",
        "ends_on" => "Hasta",
        "starts_at" => "Desde",
        "ends_at" => "Hasta",
        "numeric_value" => "Valor",
        "value_status" => "Estado del valor",
        "quality" => "Calidad",
        "excluded" => "Excluida",
        "interpretation" => "Interpretación",
        "variants" => "Variantes",
        "readings" => "Lecturas",
        "commands" => "Operaciones",
        "setpoints" => "Consignas",
        "portions" => "Porciones",
        "movements" => "Movimientos",
        "actor_id" => "Autor",
        "responsible_actor_id" => "Responsable",
        "route_revision" => "Revisión del recorrido",
        "current_revision" => "Revisión actual",
        "published_at" => "Publicado el",
        "used_at" => "Primer uso registrado",
        "editable" => "Se puede editar sin crear versión",
        "edit_revision" => "Edición",
        "before_content" => "Contenido anterior",
        "receipt" => "Resultado guardado",
        "current_version" => "Versión vigente",
        "position" => "Posición",
        "certainty" => "Certeza",
        "evidence_note" => "Evidencia",
        "plan_version_id" => "Versión del plan",
        "management" => "Gestión",
        "actions" => "Actuaciones",
        "findings" => "Hallazgos",
        "latest_revision" => "Última revisión",
        _ => return key.replace('_', " "),
    }
    .into()
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => "Sin dato".into(),
        Value::Bool(v) => if *v { "Sí" } else { "No" }.into(),
        Value::String(s) => match s.as_str() {
            "pieces" => "Piezas",
            "temperature" => "Temperatura",
            "humidity" => "Humedad",
            "open" => "Abierta",
            "following" => "En seguimiento",
            "closed" => "Cerrada",
            "pending" => "Pendiente",
            "completed" => "Completado",
            "terminal" => "Destino final",
            "confirmed" => "Confirmada",
            "uncertain" => "Incierta",
            _ => s,
        }
        .into(),
        _ => value.to_string(),
    }
}

fn href(key: &str, value: &Value, path: &str) -> Option<String> {
    if key == "action_id" && path.ends_with("/actions") {
        return value.as_str().map(|id| format!("/workspace{path}/{id}/edit"));
    }
    let id = value.as_i64()?;
    let resource = match key {
        "lot_id" => "lots",
        "chamber_id" | "destination_id" => "chambers",
        "sensor_id" => "sensors",
        "plan_id" => "plans",
        "incident_id" => "incidents",
        "source_id" => return Some(format!("/workspace/sources/{id}/processing")),
        "variant_id" => return Some(format!("/workspace/reading-variants/{id}/observations")),
        "movement_id" => return Some(format!("/workspace/movements/{id}/revisions")),
        "portion_id" => return Some(format!("/workspace/lot-portions/{id}/movements/new")),
        "revision"
            if path.ends_with("/versions")
                || path.ends_with("/revisions")
                || path.ends_with("/mappings")
                || path.ends_with("/plan-revisions")
                || path.ends_with("/observations") =>
        {
            let target = format!("{path}/{id}");
            return operations::find("get", &target).map(|_| format!("/workspace{target}"));
        }
        "id" => {
            if ["/lots", "/plans", "/chambers", "/sensors", "/incidents"].contains(&path) {
                return Some(format!("/workspace{path}/{id}"));
            }
            if path.ends_with("/portions") {
                return Some(format!("/workspace/lot-portions/{id}/movements/new"));
            }
            if path.ends_with("/deviation-runs") {
                return Some(format!("/workspace/deviation-runs/{id}"));
            }
            if path.ends_with("/identity-resolutions") {
                return Some(format!("/workspace/report-identity-resolutions/{id}"));
            }
            if path.ends_with("/incidents") {
                return Some(format!("/workspace/incidents/{id}"));
            }
            if path == "/reading-variants" {
                return Some(format!("/workspace/reading-variants/{id}/observations"));
            }
            if path == "/sources" {
                return Some(format!("/workspace/sources/{id}/processing"));
            }
            return None;
        }
        _ => return None,
    };
    Some(format!("/workspace/{resource}/{id}"))
}

pub fn content(value: &Value, path: &str) -> Value {
    if value.get("total").is_some() && value["data"].is_array() {
        return node(&value["data"], "data", path);
    }
    node(value, "", path)
}

pub fn summary(value: &Value) -> Option<String> {
    let total = value["total"].as_u64()?;
    if total == 0 {
        return Some("0 registros".into());
    }
    Some(format!("Registros {}–{} de {total}", value["from"], value["to"]))
}

pub fn plan_view(data: &Value, path: &str) -> Value {
    let plan = if data.get("plan").is_some() {
        &data["plan"]
    } else {
        &data["data"]
    };
    let chamber = plan["chamber_id"].as_i64().or_else(|| data["chamber_id"].as_i64());
    let version = &data["current_version"];
    let mut links = vec![
        json!({"label":if chamber.is_some(){"Volver a la cámara"}else{"Ver planes"},"href":chamber.map(|id|format!("/workspace/chambers/{id}")).unwrap_or("/workspace/plans".into()),"write":false}),
    ];
    if let Some(id) = plan["id"].as_i64() {
        if version.is_object() {
            links.push(
                json!({"label":"Modificar y aplicar plan","href":format!("/workspace/plans/{id}/edit"),"write":true}),
            );
            links.push(json!({"label":"Historial de versiones","href":format!("/workspace/plans/{id}/versions"),"write":false}));
            links.push(json!({"label":"Modificaciones","href":format!("/workspace/plans/{id}/edits"),"write":false}));
        } else {
            links.push(json!({"label":"Definir y aplicar primera versión","href":format!("/workspace/plans/{id}/versions/new"),"write":true}));
        }
    } else if let Some(id) = chamber {
        links.push(json!({"label":"Crear plan independiente desde otro","href":format!("/workspace/chambers/{id}/plan/new"),"write":true}));
    }
    let summary = version["revision"].as_i64().map(|revision| {
        format!(
            "Versión {revision}. {}",
            if version["editable"] == true {
                "Todavía sin uso: puedes corregirla directamente."
            } else {
                "Ya utilizada: al guardar cambios se creará una nueva versión."
            }
        )
    });
    json!({"title":plan["name"].as_str().unwrap_or("Esta cámara todavía no tiene plan"),
        "description":"Un plan independiente por cámara. Al guardar, los cambios se aplican a los lotes presentes y a las nuevas entradas, conservando su antigüedad y el historial anterior.",
        "content":node(&version["steps"],"steps",path),"links":links,"summary":summary,"details":content(data,path)})
}

fn node(value: &Value, key: &str, path: &str) -> Value {
    let path = if key == "variants" { "/reading-variants" } else { path };
    match value {
        Value::Array(rows) if !rows.is_empty() && rows.iter().all(Value::is_object) => {
            let priorities = [
                "id",
                "code",
                "name",
                "title",
                "entity_key",
                "revision",
                "chamber_id",
                "lot_id",
                "quantity",
                "status",
                "created_on",
                "occurred_on",
                "received_at",
                "observed_at",
                "numeric_value",
                "metric",
            ];
            let priorities: &[&str] = if key == "steps" {
                &[
                    "name",
                    "duration_days",
                    "temperature_min",
                    "temperature_max",
                    "humidity_min",
                    "humidity_max",
                ]
            } else {
                &priorities
            };
            let keys: Vec<String> = priorities
                .iter()
                .filter(|key| rows.iter().any(|r| r.get(**key).is_some()))
                .take(6)
                .map(|k| (*k).into())
                .collect();
            let keys = if keys.is_empty() {
                rows[0].as_object().unwrap().keys().take(5).cloned().collect()
            } else {
                keys
            };
            let columns: Vec<_> = keys
                .iter()
                .map(|k| json!({"label":label(k),"numeric": rows.iter().any(|r|r[k].is_number()) || matches!(k.as_str(),"temperature_min"|"temperature_max"|"humidity_min"|"humidity_max")}))
                .collect();
            let rows: Vec<_> = rows
                .iter()
                .map(|row| {
                    let cells: Vec<_> = keys.iter().map(|key| node(&row[key], key, path)).collect();
                    let detail: serde_json::Map<String, Value> = row
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(k, _)| !keys.contains(k))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    json!({"cells":cells,"detail":node(&Value::Object(detail),"",path)})
                })
                .collect();
            json!({"kind":"table","columns":columns,"rows":rows})
        }
        Value::Array(items) => json!({"kind":"list","items":items.iter().map(|v|node(v,key,path)).collect::<Vec<_>>()}),
        Value::Object(object) => {
            json!({"kind":"record","entries":object.iter().filter(|(k,_)| !["next_before","next_after","next_page_url","prev_page_url","first_page_url","last_page_url","links","path"].contains(&k.as_str())).map(|(k,v)|json!({"label":label(k),"content":node(v,k,path)})).collect::<Vec<_>>()})
        }
        _ => {
            json!({"kind":"value","text":if key=="duration_days" && value.is_null(){"Hasta finalizar".into()}else{text(value)},"href":href(key,value,path)})
        }
    }
}

pub fn links(op: &Operation, params: &BTreeMap<String, String>) -> Vec<Value> {
    operations::all()
        .into_iter()
        .filter(|other| {
            !other.legacy_calendar()
                && other.id != op.id
                && other
                    .path
                    .starts_with(op.path.split('/').take(2).collect::<Vec<_>>().join("/").as_str())
        })
        .filter_map(|other| {
            let url = other.url(params, true)?;
            if other.path.contains('{') && params.is_empty() {
                return None;
            }
            Some(json!({"label":other.title,"href":url,"write":other.method!="get"}))
        })
        .collect()
}

pub fn destination(op: &Operation, path: &str, data: &Value) -> String {
    if let Some(id) = data["lot_id"].as_i64() {
        return format!("/workspace/lots/{id}");
    }
    if let Some(id) = data["incident_id"].as_i64() {
        return format!("/workspace/incidents/{id}");
    }
    if op.method == "post"
        && ["/plans", "/sensors", "/incidents"].contains(&path)
        && let Some(id) = data["id"].as_i64().or_else(|| data["data"]["id"].as_i64())
    {
        return format!("/workspace{path}/{id}");
    }
    if operations::find("get", path).is_some() {
        return format!("/workspace{path}");
    }
    let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
    if operations::find("get", parent).is_some() {
        return format!("/workspace{parent}");
    }
    "/".into()
}

pub fn pagination(data: &Value, path: &str, query: &BTreeMap<String, String>) -> Vec<Value> {
    let mut links = vec![];
    for (field, parameter) in [
        ("next_before", "before"),
        ("next_after", "after"),
        ("next_before_command", "before_command"),
        ("next_before_setpoint", "before_setpoint"),
    ] {
        if let Some(next) = data.get(field).filter(|v| !v.is_null()) {
            let mut query = query.clone();
            query.insert(parameter.into(), text(next));
            let query = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(query)
                .finish();
            links.push(json!({"label":"Siguientes registros","href":format!("/workspace{path}?{query}")}));
        }
    }
    for (key, title) in [
        ("prev_page_url", "Página anterior"),
        ("next_page_url", "Página siguiente"),
    ] {
        if let Some(url) = data[key].as_str()
            && let Some((_, query)) = url.split_once('?')
        {
            links.push(json!({"label":title,"href":format!("/workspace{path}?{query}")}));
        }
    }
    links
}
