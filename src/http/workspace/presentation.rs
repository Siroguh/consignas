use super::operations::{self, Operation};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn navigation() -> Value {
    json!([
        {"label":"Lotes","href":"/workspace/lots"}, {"label":"Cámaras","href":"/workspace/chambers"},
        {"label":"Registros pendientes","href":"/workspace/lot-registrations"},
        {"label":"Planes","href":"/workspace/plans"}, {"label":"Incidencias","href":"/workspace/incidents"},
        {"label":"Sensores","href":"/workspace/sensors"}, {"label":"Captura","href":"/workspace/sources"}
    ])
}

pub fn allowed_link(link: &Value, token: &crate::models::ApiToken) -> bool {
    let Some(path) = link["href"].as_str().and_then(|href| href.strip_prefix("/workspace")) else {
        return true;
    };
    operations::all()
        .into_iter()
        .find(|op| {
            op.method != "get"
                && path
                    .strip_suffix(op.form_suffix())
                    .is_some_and(|path| op.parameters(path).is_some())
        })
        .is_none_or(|op| !op.legacy() && op.allowed(token))
}

pub fn restrict_links(value: &mut Value, token: &crate::models::ApiToken) {
    match value {
        Value::Array(values) => {
            values.retain(|value| value.get("kind").is_some() || allowed_link(value, token));
            for value in values {
                restrict_links(value, token);
            }
        }
        Value::Object(_) => {
            if !allowed_link(value, token) {
                value["href"] = Value::Null;
            }
            for value in value.as_object_mut().unwrap().values_mut() {
                restrict_links(value, token);
            }
        }
        _ => {}
    }
}

pub async fn restrict_intake_links(content: &mut Value, links: &mut Vec<Value>) -> laravel::Result<()> {
    let mut portions = BTreeSet::new();
    let mut movements = BTreeSet::new();
    collect_intake_links(content, &mut portions, &mut movements);
    for link in links.iter() {
        collect_intake_links(link, &mut portions, &mut movements);
    }
    let portions: Vec<_> = portions.into_iter().collect();
    let movements: Vec<_> = movements.into_iter().collect();
    let blocked_portions = if portions.is_empty() {
        vec![]
    } else {
        laravel::db::query!(
            "SELECT p.id FROM lot_portions p JOIN lot_intakes i ON i.lot_id=p.lot_id
            LEFT JOIN lot_intake_transfers t ON t.lot_id=i.lot_id
            LEFT JOIN effective_movements m ON m.movement_id=t.command_id
            WHERE p.id IN ({...portions}) AND (p.command_id=i.command_id OR t.lot_id IS NULL OR m.status='cancelled')"
        )
        .select_as::<i64>()
        .await?
    };
    let blocked_movements = if movements.is_empty() {
        vec![]
    } else {
        laravel::db::query!("SELECT command_id FROM lot_intake_transfers WHERE command_id IN ({...movements})")
            .select_as::<i64>()
            .await?
    };
    let mut blocked = BTreeSet::new();
    for id in blocked_portions {
        blocked.insert(format!("/workspace/lot-portions/{id}/movements/new"));
    }
    for id in blocked_movements {
        blocked.insert(format!("/workspace/movements/{id}/edit"));
        blocked.insert(format!("/workspace/movements/{id}/revisions/new"));
    }
    remove_intake_links(content, &blocked);
    links.retain(|link| !link["href"].as_str().is_some_and(|href| blocked.contains(href)));
    Ok(())
}

fn collect_intake_links(value: &Value, portions: &mut BTreeSet<i64>, movements: &mut BTreeSet<i64>) {
    if let Some(href) = value["href"].as_str() {
        if let Some(id) = href
            .strip_prefix("/workspace/lot-portions/")
            .and_then(|path| path.strip_suffix("/movements/new"))
            .and_then(|id| id.parse().ok())
        {
            portions.insert(id);
        }
        if let Some(id) = href
            .strip_prefix("/workspace/movements/")
            .and_then(|path| {
                path.strip_suffix("/edit")
                    .or_else(|| path.strip_suffix("/revisions/new"))
            })
            .and_then(|id| id.parse().ok())
        {
            movements.insert(id);
        }
    }
    match value {
        Value::Array(values) => {
            for value in values {
                collect_intake_links(value, portions, movements);
            }
        }
        Value::Object(object) => {
            for value in object.values() {
                collect_intake_links(value, portions, movements);
            }
        }
        _ => {}
    }
}

fn remove_intake_links(value: &mut Value, blocked: &BTreeSet<String>) {
    match value {
        Value::Array(values) => {
            for value in values {
                remove_intake_links(value, blocked);
            }
        }
        Value::Object(object) => {
            if object
                .get("href")
                .and_then(Value::as_str)
                .is_some_and(|href| blocked.contains(href))
            {
                object.insert("href".into(), Value::Null);
            }
            for value in object.values_mut() {
                remove_intake_links(value, blocked);
            }
        }
        _ => {}
    }
}

pub fn available_link(link: &Value, data: &Value, path: &str) -> bool {
    let href = link["href"].as_str().unwrap_or("");
    if path.starts_with("/lot-registrations/")
        && data["status"] == "published"
        && (href == format!("/workspace{path}/edit") || href == format!("/workspace{path}/publication/new"))
    {
        return false;
    }
    if href.ends_with("/intake/edit") {
        return data["intake"].is_object() || path.ends_with("/intake") && data["data"].is_object();
    }
    if data["editable"] == false && href == format!("/workspace{path}/edit") {
        return false;
    }
    if let Some(archived) = data.get("archived_at") {
        if href == format!("/workspace{path}/archive/new") {
            return archived.is_null() && data["kind"] != "terminal";
        }
        if href == format!("/workspace{path}/archive/restore") {
            return !archived.is_null() && data["kind"] != "terminal";
        }
    }
    !(data["kind"] == "terminal" && href == format!("/workspace{path}/edit"))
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
        "intake" => "Entrada y estancia inicial en la cámara 102",
        "received_on" => "Entrada en 102",
        "due_on" => "Salida de 102 / Entrada destino (calculada)",
        "exit_on" => "Salida de 102 (calculada)",
        "destination_entered_on" => "Entrada en destino (calculada)",
        "destination_id" => "Cámara siguiente",
        "timezone" => "Zona horaria",
        "state" => "Estado",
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
        "registration_id" => "Registro de datos",
        "gaps" => "Tramos desconocidos",
        "pending" => "Información pendiente",
        "current_confirmed" => "Distribución actual confirmada",
        "fact_basis" => "Naturaleza del hecho",
        "new_evidence_since_closure" => "Evidencia nueva desde el cierre",
        "content" => "Datos conocidos",
        "movement_id" => "Movimiento",
        "expected_revision" => "Revisión examinada",
        "input" => "Procedencia",
        "input_portion_id" | "portion_id" => "Porción",
        "branch" => "Rama",
        "outputs" => "Porciones resultantes",
        "command_id" => "Operación",
        "history_knowledge" => "Conocimiento del recorrido histórico",
        "from" => "Desde (incluido)",
        "to" => "Hasta (excluido)",
        "before" => "Antes",
        "after" => "Después",
        "position_confirmation" => "Confirmación de presencia",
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
            "position_confirmation" => "Presencia confirmada; fecha física del traslado desconocida",
            "declared_movement" => "Traslado declarado",
            "unknown_route" => "Recorrido desconocido; evaluación pendiente",
            "corrected" => "Vigente",
            "cancelled" => "Cancelado",
            "moved" => "Trasladada",
            "remainder" => "Remanente",
            "restored" => "Restituida",
            "published" => "Publicado",
            "transferred" => "Trasladado",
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
        "registration_id" => "lot-registrations",
        "chamber_id" | "destination_id" => "chambers",
        "sensor_id" => "sensors",
        "plan_id" => "plans",
        "incident_id" => "incidents",
        "source_id" => "sources",
        "variant_id" => return Some(format!("/workspace/reading-variants/{id}/observations")),
        "movement_id" => return Some(format!("/workspace/movements/{id}")),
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
                return Some(format!("/workspace/sources/{id}"));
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

pub fn description(value: &Value) -> Option<String> {
    let gaps = value["history_knowledge"]["gaps"].as_array()?;
    if gaps.is_empty() {
        return None;
    }
    Some(format!(
        "{} tramos del recorrido siguen pendientes. La distribución actual está registrada, pero esos periodos históricos no se atribuyen a ninguna cámara ni se evalúan como falta de lecturas. Consulta Conocimiento del recorrido histórico para ver sus fechas.",
        gaps.len()
    ))
}

pub fn plan_view(data: &Value, path: &str, historical: bool) -> Value {
    let plan = if data.get("plan").is_some() {
        &data["plan"]
    } else {
        &data["data"]
    };
    let chamber = plan["chamber_id"].as_i64().or_else(|| data["chamber_id"].as_i64());
    let version = &data["current_version"];
    let historical = historical || (version.is_object() && version["plan_id"] != plan["id"]);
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
        links.push(json!({"label":"Crear y aplicar plan independiente","href":format!("/workspace/chambers/{id}/plan/new"),"write":true}));
    }
    if historical || !plan["archived_at"].is_null() {
        links.retain(|link| link["write"] != true);
    }
    if historical {
        links.retain(|link| {
            !link["href"]
                .as_str()
                .is_some_and(|href| href.starts_with("/workspace/plans/"))
        });
        if let (Some(id), Some(revision)) = (version["plan_id"].as_i64(), version["revision"].as_i64()) {
            links.push(json!({"label":"Ver versión consultada","href":format!("/workspace/plans/{id}/versions/{revision}"),"write":false}));
        }
        if let Some(chamber) = chamber {
            links.push(json!({"label":"Ver plan actual de la cámara","href":format!("/workspace/chambers/{chamber}/plan"),"write":false}));
        }
    }
    let summary = version["revision"].as_i64().map(|revision| {
        format!(
            "Versión {revision}. {}",
            if historical {
                "Consulta histórica de la versión aplicada en ese momento."
            } else if !plan["archived_at"].is_null() {
                "Plan archivado: consulta del historial."
            } else if version["editable"] == true {
                "Los cambios se publican en una nueva versión."
            } else {
                "No admite corrección directa: al guardar cambios se creará una nueva versión."
            }
        )
    });
    json!({"title":if historical {version["title"].as_str().unwrap_or("Consulta histórica del plan")} else {plan["name"].as_str().unwrap_or("Esta cámara todavía no tiene plan")},
        "description":if historical {"Esta consulta conserva la versión aplicada en el instante seleccionado. Para modificar el plan, abre su estado actual."} else {"Un plan independiente por cámara. Al guardar, los cambios se aplican a los lotes presentes y a las nuevas entradas, conservando su antigüedad y el historial anterior."},
        "content":node(&version["steps"],"steps",path),"links":links,"summary":summary,"details":content(data,path)})
}

fn node(value: &Value, key: &str, path: &str) -> Value {
    let path = match key {
        "lots" | "lot" => "/lots",
        "incidents" | "incident" => "/incidents",
        "chambers" | "chamber" => "/chambers",
        "sensors" | "sensor" => "/sensors",
        "sources" | "source" => "/sources",
        "plans" | "plan" => "/plans",
        "variants" => "/reading-variants",
        "steps" | "rules" | "findings" | "limits" | "management" => "",
        _ => path,
    };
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
            !other.legacy()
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
    if let Some(id) = data["registration_id"].as_i64() {
        return format!("/workspace/lot-registrations/{id}");
    }
    if let Some(id) = data["incident_id"].as_i64() {
        return format!("/workspace/incidents/{id}");
    }
    if op.method == "post"
        && ["/plans", "/sensors", "/incidents", "/chambers"].contains(&path)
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
