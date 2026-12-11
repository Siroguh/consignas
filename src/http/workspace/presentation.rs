use super::{
    display,
    operations::{self, Operation},
    references,
};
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
        "destination_id" => "Destino",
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
        _ => {
            return display::label(key)
                .map(str::to_owned)
                .unwrap_or_else(|| key.replace('_', " "));
        }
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
        "registration_id" => "lot-registrations",
        "lot_id" | "reference_lot_id" | "next_reference_lot_id" | "published_lot_id" => "lots",
        "chamber_id" | "destination_id" | "origin_chamber_id" | "source_chamber_id" | "initial_destination_id" => {
            "chambers"
        }
        "sensor_id" => "sensors",
        "plan_id" | "source_plan_id" => "plans",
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
    if value["data"].is_array()
        && (value.get("total").is_some()
            || value
                .as_object()
                .is_some_and(|o| o.keys().all(|k| k == "data" || pagination_key(k))))
    {
        return node(&value["data"], "data", path);
    }
    node(value, "", path)
}

pub async fn present(value: &Value, path: &str) -> laravel::Result<Value> {
    let mut result = content(value, path);
    resolve(&mut result).await?;
    Ok(result)
}

pub async fn resolve(content: &mut Value) -> laravel::Result<()> {
    references::resolve(content).await
}

pub async fn heading(title: &str, params: &BTreeMap<String, String>) -> laravel::Result<String> {
    references::heading(title, params).await
}

pub fn page_description(path: &str) -> &'static str {
    if path.ends_with("/trace") {
        "Operaciones del lote y cambios que afectaron a las condiciones de sus cámaras, incluidos los de otros lotes. La columna Lote identifica el lote de cada operación. Las correcciones conservan los registros originales."
    } else if path.ends_with("/route") {
        "Recorrido vigente entre cámaras, con las fechas y piezas de cada movimiento y las correcciones ya aplicadas."
    } else if path.ends_with("/portions") {
        "Dónde están las piezas del lote. Cada fila corresponde a una porción; los filtros permiten consultar también las que ya se han trasladado."
    } else if path.ends_with("/readings") {
        "Lecturas del sensor y su interpretación vigente. Las fechas se muestran en hora de Madrid; los filtros indican expresamente cuándo requieren UTC."
    } else if path.ends_with("/revisions") || path.ends_with("/changes") || path.ends_with("/edits") {
        "Cambios registrados, con su fecha, autor y motivo. Abre una revisión para consultar sus datos."
    } else {
        ""
    }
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
        "operations" | "commands" => "/production-commands",
        "movements" => "/movements",
        "outputs" | "portions" => "/lot-portions",
        "steps" | "rules" | "findings" | "limits" | "management" | "snapshot" | "payload" | "receipt" | "input"
        | "definition" => "",
        _ => path,
    };
    match value {
        Value::Array(rows) if !rows.is_empty() && rows.iter().all(Value::is_object) => {
            let rows: Vec<_> = rows.iter().map(|row| readable_record(row, key)).collect();
            let priorities = [
                "code",
                "name",
                "title",
                "occurred_on",
                "effective_on",
                "observed_at",
                "kind",
                "lot_id",
                "chamber_id",
                "input_portion_id",
                "destination_id",
                "quantity",
                "initial_quantity",
                "numeric_value",
                "metric",
                "status",
                "state",
                "created_on",
                "received_at",
                "recorded_at",
                "actor_id",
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
            } else if matches!(key, "operations" | "commands") {
                &[
                    "occurred_on",
                    "kind",
                    "lot_id",
                    "quantity",
                    "destination_id",
                    "actor_id",
                ]
            } else if key == "movements" {
                &[
                    "occurred_on",
                    "input_portion_id",
                    "destination_id",
                    "quantity",
                    "status",
                ]
            } else if key == "setpoints" {
                &["effective_on", "chamber_id", "cause", "quantity_present", "actor_id"]
            } else if path.ends_with("/readings") {
                &[
                    "reading_observed_at",
                    "numeric_value",
                    "unit",
                    "value_status",
                    "quality",
                    "excluded",
                ]
            } else if path.ends_with("/versions") || path.ends_with("/revisions") {
                &["revision", "title", "recorded_at", "published_at", "actor_id", "reason"]
            } else {
                &priorities
            };
            let keys: Vec<String> = priorities
                .iter()
                .filter(|key| !technical_field(key, path) && rows.iter().any(|r| r.get(**key).is_some()))
                .take(6)
                .map(|k| (*k).into())
                .collect();
            let keys = if keys.is_empty() {
                rows[0]
                    .as_object()
                    .unwrap()
                    .keys()
                    .filter(|k| !technical_field(k, path) && !pagination_key(k))
                    .take(5)
                    .cloned()
                    .collect()
            } else {
                keys
            };
            let columns: Vec<_> = keys
                .iter()
                .map(|k| json!({"label":label(k),"numeric": !k.ends_with("_id") && (rows.iter().any(|r|r[k].is_number()) || matches!(k.as_str(),"quantity"|"initial_quantity"|"numeric_value"|"temperature_min"|"temperature_max"|"humidity_min"|"humidity_max"))}))
                .collect();
            let rows: Vec<_> = rows
                .iter()
                .map(|row| {
                    let target = record_href(row, path);
                    let cells: Vec<_> = keys
                        .iter()
                        .map(|key| property(&row[key], key, path, target.as_deref()))
                        .collect();
                    let detail: serde_json::Map<String, Value> = row
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(k, _)| !keys.contains(k))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    json!({"cells":cells,"detail":node(&Value::Object(detail),"",path),"href":target})
                })
                .collect();
            json!({"kind":"table","columns":columns,"rows":rows})
        }
        Value::Array(items) => {
            let item_key = match key {
                "lots" => "lot_id",
                "chambers" => "chamber_id",
                "sensors" => "sensor_id",
                _ => key,
            };
            json!({"kind":"list","empty":empty_message(key),"items":items.iter().map(|v|node(v,item_key,path)).collect::<Vec<_>>()})
        }
        Value::Object(object) => {
            let target = record_href(value, path);
            let mut fields: Vec<_> = object.iter().filter(|(k, _)| !pagination_key(k)).collect();
            fields.sort_by_key(|(k, _)| priority(k));
            let entries: Vec<_> = fields.iter().filter(|(k,_)| !technical_field(k, path)).map(|(k,v)| {
                json!({"label":if k.as_str()=="data" {"Información principal".into()} else {label(k)},"content":property(v,k,path,target.as_deref())})
            }).collect();
            let technical: Vec<_> = fields
                .iter()
                .filter(|(k, _)| technical_field(k, path))
                .map(|(k, v)| json!({"label":label(k),"content":node(v,k,"")}))
                .collect();
            json!({"kind":"record","entries":entries,"technical":technical})
        }
        _ => {
            json!({"kind":"value","text":if key=="duration_days" && value.is_null(){"Hasta finalizar".into()}else{display::text(key,value)},"title":value.as_str().filter(|_| key.ends_with("_at")),"href":href(key,value,path),"reference":references::reference(key,value)})
        }
    }
}

fn property(value: &Value, key: &str, path: &str, target: Option<&str>) -> Value {
    let mut result = node(value, key, path);
    if matches!(key, "code" | "name" | "title")
        && value.is_string()
        && let Some(href) = target
    {
        result["href"] = json!(href);
    }
    result
}

fn record_href(row: &Value, path: &str) -> Option<String> {
    if let Some(target) = href("registration_id", &row["registration_id"], path) {
        return Some(target);
    }
    if let Some(target) = href("action_id", &row["action_id"], path) {
        return Some(target);
    }
    if let Some(target) = href("revision", &row["revision"], path) {
        return Some(target);
    }
    if let Some(id) = row["variant_id"].as_i64() {
        return Some(format!("/workspace/reading-variants/{id}/observations"));
    }
    if let Some(id) = row["movement_id"].as_i64() {
        return Some(format!("/workspace/movements/{id}"));
    }
    href("id", &row["id"], path).or_else(|| {
        let id = row["id"].as_i64()?;
        if ["/lots", "/chambers", "/plans", "/sensors", "/incidents", "/sources"]
            .iter()
            .any(|root| path == format!("{root}/{id}"))
        {
            return Some(format!("/workspace{path}"));
        }
        None
    })
}

fn readable_record(row: &Value, key: &str) -> Value {
    let mut row = row.clone();
    if row["observation"].is_object() {
        for field in ["numeric_value", "unit", "value_status", "quality", "excluded"] {
            row[field] = row["observation"][field].clone();
        }
        row["reading_observed_at"] = row["observation"]["observed_at"].clone();
    }
    if matches!(key, "operations" | "commands") {
        for field in [
            "quantity",
            "destination_id",
            "chamber_id",
            "received_on",
            "code",
            "lot_id",
        ] {
            let value = row["payload"]["input"][field].clone();
            let value = if value.is_null() {
                row["payload"][field].clone()
            } else {
                value
            };
            if !value.is_null() && row.get(field).is_none() {
                row[field] = value;
            }
        }
        for field in ["quantity", "lot_id"] {
            if row.get(field).is_none() && !row["receipt"][field].is_null() {
                row[field] = row["receipt"][field].clone();
            }
        }
    }
    row
}

fn pagination_key(key: &str) -> bool {
    key.starts_with("next_")
        && matches!(
            key,
            "next_before" | "next_after" | "next_before_command" | "next_before_setpoint"
        )
        || matches!(
            key,
            "next_page_url"
                | "prev_page_url"
                | "first_page_url"
                | "last_page_url"
                | "links"
                | "path"
                | "current_page"
                | "last_page"
                | "per_page"
        )
}

fn technical(key: &str) -> bool {
    if references::resource(key).is_some() {
        return false;
    }
    matches!(
        key,
        "id" | "command_id"
            | "operation_id"
            | "entity_key"
            | "code_hash"
            | "payload"
            | "receipt"
            | "sealed_at"
            | "revision"
            | "current_revision"
            | "catalogue_revision"
            | "edit_revision"
            | "route_revision"
            | "lot_revision"
            | "timezone"
            | "editable"
            | "movement_time_precision"
            | "setpoint_basis"
            | "installation_key"
    ) || key.ends_with("_id")
        || key.ends_with("_hash")
        || key.starts_with("expected_")
        || label(key) == key.replace('_', " ")
}

fn technical_field(key: &str, path: &str) -> bool {
    if key == "revision" && (path.ends_with("/versions") || path.ends_with("/revisions")) {
        return false;
    }
    technical(key)
        || key == "code"
            && ["/chambers", "/plans", "/sources", "/sensors"]
                .iter()
                .any(|root| path == *root || path.starts_with(&format!("{root}/")))
}

fn priority(key: &str) -> usize {
    [
        "code",
        "name",
        "title",
        "data",
        "lot",
        "status",
        "state",
        "created_on",
        "received_on",
        "due_on",
        "occurred_on",
        "effective_on",
        "quantity",
        "initial_quantity",
        "unfinished_quantity",
        "finished",
        "lot_id",
        "chamber_id",
        "input_portion_id",
        "destination_id",
        "metric",
        "numeric_value",
        "unit",
        "description",
        "reason",
        "actor_id",
        "responsible_actor_id",
        "recorded_at",
        "intake",
        "movements",
        "operations",
        "setpoints",
    ]
    .iter()
    .position(|k| *k == key)
    .unwrap_or(100)
}

fn empty_message(key: &str) -> &'static str {
    match key {
        "operations" | "commands" => "Todavía no hay operaciones registradas.",
        "movements" => "Este lote todavía no tiene movimientos.",
        "setpoints" => "No hay consignas registradas para esta consulta.",
        "readings" => "No hay lecturas en el periodo seleccionado.",
        "revisions" => "No se han registrado correcciones.",
        "unknown_intervals" => "No hay tramos pendientes de completar.",
        _ => "No hay resultados para esta consulta.",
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
