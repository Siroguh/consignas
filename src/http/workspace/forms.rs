use super::operations::Operation;
use laravel::db;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Serialize)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub kind: String,
    pub required: bool,
    pub value: Value,
    pub help: String,
    pub options: Vec<Value>,
    pub children: Vec<Field>,
    pub rows: Vec<Vec<Field>>,
    pub constraints: Constraints,
}

#[derive(Clone, Default, Serialize)]
pub struct Constraints {
    pub min: Option<String>,
    pub max: Option<String>,
    pub step: Option<String>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub pattern: Option<String>,
    pub max_items: Option<usize>,
}

fn field(name: &str, label: &str, kind: &str) -> Field {
    let mut constraints = Constraints::default();
    match kind {
        "number" | "lookup" => {
            constraints.min = Some("1".into());
            constraints.max = Some(i64::MAX.to_string());
            constraints.step = Some("1".into());
        }
        "decimal" => {
            constraints.step = Some("any".into());
        }
        "date" => {
            constraints.min = Some("0001-01-01".into());
            constraints.max = Some("9999-12-31".into());
        }
        "datetime-local" => {
            constraints.step = Some("0.001".into());
        }
        "text" => {
            constraints.max_length = Some(255);
            constraints.pattern = Some(r".*\S.*".into());
        }
        _ => {}
    }
    match name {
        "quantity" => {
            constraints.min = Some("1".into());
            constraints.step = Some("1".into());
        }
        "humidity_min" | "humidity_max" => {
            constraints.min = Some("0".into());
            constraints.max = Some("100".into());
        }
        "permitted_below" | "permitted_above" => {
            constraints.min = Some("0".into());
        }
        "limit" | "per_page" => {
            constraints.max = Some("100".into());
        }
        "expected_revision" | "expected_edit_revision" => {
            constraints.min = Some("0".into());
            constraints.max = Some("2147483646".into());
        }
        "duration_days" | "position" | "revision" => {
            constraints.max = Some(i32::MAX.to_string());
        }
        "reason" | "evidence_note" | "parse_error" => {
            constraints.max_length = Some(4096);
        }
        "description" => {
            constraints.max_length = Some(10000);
        }
        "evidence" => {
            constraints.max_length = Some(16384);
        }
        "entity_key" => {
            constraints.min_length = Some(8);
            constraints.max_length = Some(255);
            constraints.pattern = Some(r"sensor\..+".into());
        }
        "action" | "action_id" => {
            constraints.pattern =
                Some("[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}".into());
            constraints.max_length = Some(36);
        }
        _ => {}
    }
    Field {
        name: name.into(),
        label: label.into(),
        kind: kind.into(),
        required: true,
        value: Value::Null,
        help: String::new(),
        options: vec![],
        children: vec![],
        rows: vec![],
        constraints,
    }
}

impl Field {
    fn optional(mut self) -> Self {
        self.required = false;
        self
    }
    fn value(mut self, value: impl Into<Value>) -> Self {
        self.value = value.into();
        self
    }
    fn help(mut self, help: &str) -> Self {
        self.help = help.into();
        self
    }
}

fn choice(name: &str, label: &str, values: &[(&str, &str)]) -> Field {
    let mut f = field(name, label, "select");
    f.options = values
        .iter()
        .map(|(value, label)| json!({"value":value,"label":label}))
        .collect();
    f
}
fn group(name: &str, label: &str, kind: &str, children: Vec<Field>) -> Field {
    let mut f = field(name, label, kind);
    f.children = children;
    if kind == "list" {
        f.constraints.max_items = Some(if name == "rules" {
            100
        } else if name == "descendants" {
            999
        } else {
            1000
        });
    }
    f
}
fn command() -> Field {
    field("command_id", "Identificador de la operación", "hidden").value(laravel::str::uuid().to_string())
}
fn reason() -> Field {
    field("reason", "Motivo", "textarea")
}
fn revision() -> Field {
    field("expected_revision", "Revisión actual", "number")
        .value(0)
        .help("Se comprueba al guardar para evitar sobrescribir cambios de otra persona.")
}
fn limits() -> Vec<Field> {
    vec![
        field("temperature_min", "Temperatura mínima (°C)", "decimal"),
        field("temperature_max", "Temperatura máxima (°C)", "decimal"),
        field("humidity_min", "Humedad mínima (%)", "decimal"),
        field("humidity_max", "Humedad máxima (%)", "decimal"),
    ]
}
fn references() -> Field {
    group(
        "reference_choices",
        "Referencias en caso de empate",
        "list",
        vec![
            field("chamber_id", "Cámara", "lookup"),
            field("lot_id", "Lote de referencia", "lookup"),
        ],
    )
    .optional()
    .help("Solo cuando hay varios lotes con la misma antigüedad y es necesario elegir una referencia.")
}
fn status() -> Field {
    choice(
        "status",
        "Estado",
        &[("corrected", "Corregido"), ("cancelled", "Cancelado")],
    )
}
fn before() -> Vec<Field> {
    vec![
        field("before", "Continuación de la consulta", "hidden").optional(),
        field("limit", "Resultados por página", "number").value(50),
    ]
}
fn range() -> Vec<Field> {
    vec![
        field("from", "Desde (UTC)", "datetime-local"),
        field("to", "Hasta (UTC)", "datetime-local"),
    ]
}
fn incident() -> Vec<Field> {
    vec![
        field("title", "Título", "text"),
        field("description", "Descripción", "textarea"),
        field("occurred_on", "Fecha del hecho", "date").optional(),
    ]
}
fn intake(date_field: &str) -> Vec<Field> {
    vec![
        field(date_field, "Entrada en 102", "date"),
        field("destination_id", "Cámara de destino después de la 102", "lookup")
            .help("Cámara activa a la que pasará el lote tras 15 días naturales en la cámara 102."),
    ]
}
fn definition() -> Vec<Field> {
    vec![
        status(),
        field("destination_id", "Destino", "lookup").optional(),
        field("quantity", "Piezas", "decimal").optional(),
        field("occurred_on", "Fecha del movimiento", "date"),
    ]
}

pub fn schema(name: &str) -> Vec<Field> {
    match name {
        "page" => vec![field("per_page", "Resultados por página", "number").value(50)],
        "catalogue" => vec![
            choice(
                "include_archived",
                "Incluir archivados",
                &[("false", "No"), ("true", "Sí")],
            )
            .value("false"),
            field("per_page", "Resultados por página", "number").value(50),
        ],
        "sensors" => {
            let mut f = schema("catalogue");
            f.insert(0, field("source_id", "Fuente", "lookup").optional());
            f
        }
        "before" => before(),
        "actions" => {
            let mut fields = before();
            fields.insert(
                0,
                choice(
                    "view",
                    "Vista de actuaciones",
                    &[("current", "Actuaciones vigentes"), ("history", "Historial completo")],
                )
                .value("current"),
            );
            fields.push(field("action_id", "Actuación concreta", "text").optional());
            fields
        }
        "incidents" => {
            let mut f = before();
            f.insert(0, field("lot_id", "Lote", "lookup").optional());
            f
        }
        "portions" => vec![
            choice(
                "include_consumed",
                "Incluir porciones consumidas",
                &[("false", "No"), ("true", "Sí")],
            )
            .value("false"),
            field("after", "Continuación de la consulta", "hidden").optional(),
            field("limit", "Resultados por página", "number").value(50),
        ],
        "trace" => vec![
            field("before_command", "Continuación de operaciones", "hidden").optional(),
            field("before_setpoint", "Continuación de consignas", "hidden").optional(),
            field("limit", "Resultados por página", "number").value(50),
        ],
        "on" => vec![field("on", "Fecha de consulta", "date")],
        "preview" => vec![
            field("revision", "Revisión del calendario", "number"),
            field("created_on", "Fecha de origen del lote", "date"),
            field("on", "Fecha que se quiere calcular", "date"),
        ],
        "chamber_sensors" => vec![
            field("at", "Instante de consulta (UTC)", "datetime-local"),
            field("after", "Continuación de la consulta", "hidden").optional(),
            choice(
                "include_archived",
                "Incluir archivados",
                &[("false", "No"), ("true", "Sí")],
            )
            .value("false"),
            field("limit", "Resultados por página", "number").value(50),
        ],
        "range" => range(),
        "deviations" => {
            let mut f = range();
            f.extend([
                field("minimum", "Límite mínimo", "decimal"),
                field("maximum", "Límite máximo", "decimal"),
                field("duration_hours", "Duración mínima (horas)", "decimal").optional(),
            ]);
            f
        }
        "readings" => vec![
            field("received_from", "Recibidas desde (UTC)", "datetime-local"),
            field("received_to", "Recibidas hasta (UTC)", "datetime-local"),
            field("reading_id", "Lectura concreta", "number").optional(),
            field("after", "Continuación de la consulta", "hidden").optional(),
            field("limit", "Resultados por página", "number").value(50),
        ],
        "resolutions" => {
            let mut f = before();
            f.push(field("reading_id", "Lectura", "number").optional());
            f
        }
        "plan" => vec![
            command(),
            field("code", "Código del plan", "text"),
            field("name", "Nombre", "text"),
            reason(),
        ],
        "history_knowledge" => vec![command(),revision(),reason(),history_gaps()],
        "registration_publication"=>vec![command(),revision(),reason()],
        "registration"=>vec![command(),revision(),reason(),group("document","Datos conocidos","object",vec![
            field("code","Código del lote","text").optional(),field("quantity","Piezas de entrada","decimal").optional(),
            field("received_on","Entrada en 102","date").optional(),field("destination_id","Primer destino después de 102","lookup").optional(),
            choice("current_confirmed","¿El recorrido y las confirmaciones describen todas las piezas que quedan hoy?",&[("false","Pendiente de confirmar"),("true","Sí, distribución actual confirmada")]).value("false"),
            group("movements","Hechos posteriores a la estancia inicial","list",vec![
                field("input","Porción de origen","text").optional().value("intake").help("intake: salida inicial de 102. Para usar la salida de una fila anterior: 1:moved (trasladada) o 1:remainder (remanente), cambiando 1 por el número de fila."),
                field("quantity","Piezas","decimal").optional(),field("destination_id","Destino o ubicación confirmada","lookup").optional(),
                field("occurred_on","Fecha del movimiento o de confirmación de presencia","date").optional(),
                choice("position_confirmation","Tipo de hecho",&[("false","Traslado realizado con fecha conocida"),("true","Presencia confirmada; traslado desconocido")]).value("false"),
            ]).optional().help("Solo hechos conocidos. Una confirmación de presencia no acredita cuándo se trasladaron las piezas. Declara el tramo histórico desconocido hasta esa fecha."),
            history_gaps(),field("pending","Información pendiente de completar","textarea").optional(),
        ])],
        "lot" => {
            let mut fields = vec![
                command(),
                field("code", "Código del lote", "text"),
                field("quantity", "Número de piezas", "decimal"),
            ];
            fields.extend(intake("occurred_on"));
            fields.push(reason());
            fields
        }
        "lot_intake" => {
            let mut fields = vec![
                command(),
                revision(),
                field("expected_route_revision", "Revisión actual del recorrido", "number"),
            ];
            fields.extend(intake("received_on"));
            fields.push(reason());
            fields.extend(schema("movement_revision").into_iter().filter(|field|field.name=="descendants"));
            fields
        }
        "movement" => vec![
            command(),
            field("quantity", "Piezas que se trasladan", "decimal"),
            field("destination_id", "Destino", "lookup"),
            field("occurred_on", "Fecha del traslado", "date"),
            field("next_reference_lot_id", "Nueva referencia si hay empate", "lookup").optional(),
            reason(),
        ],
        "revision" | "chamber_revision" => vec![command(), revision(), reason()],
        "chamber" => vec![
            command(),
            field("code", "Código", "text"),
            field("name", "Nombre", "text"),
            choice("kind", "Tipo", &[("chamber", "Cámara"), ("storage", "Almacén")]),
            reason(),
        ],
        "chamber_edit" => vec![command(), revision(), field("name", "Nombre", "text"), reason()],
        "sensor_edit" => vec![command(), revision(), field("name", "Nombre", "text"), reason()],
        "sensor" => vec![
            command(),
            field("source_id", "Fuente de captura", "lookup"),
            field("entity_key", "Entidad de Home Assistant", "text").help("Por ejemplo: sensor.camara_1_temperatura"),
            choice(
                "metric",
                "Magnitud",
                &[("temperature", "Temperatura"), ("humidity", "Humedad")],
            ),
            field("name", "Nombre del sensor", "text"),
            reason(),
        ],
        "chamber_plan" => {
            let mut fields = schema("version");
            fields.retain(|field| !matches!(field.name.as_str(), "expected_revision" | "expected_edit_revision"));
            for field in &mut fields {
                if matches!(field.name.as_str(), "title" | "steps") {
                    field.required = false;
                }
            }
            fields.insert(1, field("source_plan_id", "Copiar el plan de", "lookup").optional().help("Para copiar, elige un plan y deja título y etapas vacíos. Para empezar desde cero, deja esta opción vacía y completa título y etapas."));
            fields
        }
        "plan_edit" | "version_edit" => {
            let mut fields = schema("version");
            fields.insert(3, field("expected_editable", "Corrección directa disponible", "hidden"));
            fields
        }
        "version" => {
            let rules = group("rules", "Reglas de desviación", "list", vec![choice("metric", "Magnitud", &[("temperature","Temperatura"),("humidity","Humedad")]),choice("mode", "Cómputo", &[("continuous","Continuo"),("cumulative","Acumulado")]),field("permitted_below", "Tolerancia por debajo", "decimal").value("0"),field("permitted_above", "Tolerancia por encima", "decimal").value("0"),field("duration_hours", "Duración (horas)", "decimal").value("8"),field("window_hours", "Ventana acumulada (horas)", "decimal").optional()]).optional().help("Si se deja vacío se aplican las reglas predeterminadas del backend: ocho horas continuas para cada magnitud.");
            let mut step = vec![
                field("name", "Nombre de la etapa", "text"),
                field("duration_days", "Duración en días", "number")
                    .optional()
                    .help("Dejar vacío en la última etapa, que termina con la salida."),
            ];
            step.extend(limits());
            step.push(rules);
            vec![
                command(),
                revision(),
                field("expected_edit_revision", "Edición actual", "number").value(0),
                field("title", "Título de la versión", "text"),
                reason(),
                group("steps", "Etapas del plan", "list", step),
            ]
        }
        "calendar" => vec![
            command(),
            revision(),
            reason(),
            group(
                "intervals",
                "Periodos de aplicación",
                "list",
                vec![
                    field("plan_version_id", "Versión publicada del plan", "lookup"),
                    field("starts_on", "Desde", "date"),
                    field("ends_on", "Hasta (exclusivo)", "date").optional(),
                ],
            )
            .optional(),
        ],
        "mapping" => vec![
            command(),
            revision(),
            reason(),
            group(
                "intervals",
                "Asignaciones",
                "list",
                vec![
                    field("chamber_id", "Cámara", "lookup"),
                    field("starts_at", "Desde (UTC)", "datetime-local"),
                    field("ends_at", "Hasta (UTC, exclusivo)", "datetime-local").optional(),
                    field("position", "Posición", "number").value(1),
                    choice(
                        "certainty",
                        "Certeza",
                        &[
                            ("recorded", "Registrada"),
                            ("confirmed", "Confirmada"),
                            ("uncertain", "Incierta"),
                        ],
                    ),
                    field("evidence_note", "Evidencia de la asignación", "textarea"),
                ],
            )
            .optional(),
        ],
        "manual" => vec![
            command(),
            revision(),
            reason(),
            group("limits", "Límites de la consigna", "object", limits()),
        ],
        "withdrawal" => vec![
            command(),
            revision(),
            field("manual_id", "Consigna que se retira", "number"),
            reason(),
        ],
        "lot_revision" => vec![
            command(),
            revision(),
            field("expected_route_revision", "Revisión actual del recorrido", "number"),
            field("code", "Código del lote", "text"),
            field("created_on", "Fecha de origen", "date"),
            reason(),
            references(),
        ],
        "movement_revision" => {
            let mut fields = vec![
                command(),
                revision(),
                field("expected_route_revision", "Revisión actual del recorrido", "number").optional(),
            ];
            fields.extend(definition());
            fields.extend([
                reason(),
                references(),
                group(
                    "descendants",
                    "Correcciones de movimientos posteriores",
                    "list",
                    vec![
                        field("movement_id", "Movimiento", "lookup"),
                        revision(),
                        group("definition", "Corrección", "object", definition()),
                        group(
                            "input",
                            "Origen tras rehacer el recorrido",
                            "object",
                            vec![
                                field("movement_id", "Movimiento de origen", "lookup"),
                                choice(
                                    "branch",
                                    "Porción",
                                    &[
                                        ("moved", "Trasladada"),
                                        ("remainder", "Restante"),
                                        ("restored", "Restaurada"),
                                    ],
                                ),
                            ],
                        )
                        .optional(),
                    ],
                )
                .optional(),
            ]);
            fields
        }
        "incident" => {
            let mut f = vec![field("lot_id", "Lote", "lookup")];
            f.extend(incident());
            f
        }
        "incident_edit" => incident(),
        "management" => vec![
            choice(
                "status",
                "Estado de la gestión",
                &[
                    ("open", "Abierta"),
                    ("following", "En seguimiento"),
                    ("closed", "Cerrada"),
                ],
            ),
            field("responsible_actor_id", "Responsable", "lookup").optional(),
        ],
        "action" => vec![field("description", "Descripción de la actuación", "textarea")],
        "observation" => vec![
            command(),
            revision(),
            reason(),
            group(
                "interpretation",
                "Interpretación",
                "object",
                vec![
                    choice(
                        "value_status",
                        "Estado del valor",
                        &[
                            ("numeric", "Numérico"),
                            ("unknown", "Desconocido"),
                            ("unavailable", "No disponible"),
                            ("invalid", "Inválido"),
                        ],
                    ),
                    field("numeric_value", "Valor numérico", "decimal").optional(),
                    field("unit", "Unidad", "text").optional(),
                    field("observed_at", "Instante observado (UTC)", "datetime-local").optional(),
                    field("parse_error", "Error de interpretación", "textarea").optional(),
                    choice(
                        "quality",
                        "Calidad",
                        &[("recorded", "Registrada"), ("disputed", "En discusión")],
                    ),
                    choice(
                        "excluded",
                        "Excluir de los cálculos",
                        &[("false", "No"), ("true", "Sí")],
                    )
                    .value("false"),
                ],
            ),
        ],
        "resolution" => vec![
            command(),
            field("left_reading_id", "Primera lectura", "number"),
            field("right_reading_id", "Segunda lectura", "number"),
            revision(),
            field(
                "expected_left_variant_count",
                "Variantes actuales de la primera lectura",
                "number",
            ),
            field(
                "expected_right_variant_count",
                "Variantes actuales de la segunda lectura",
                "number",
            ),
            choice(
                "decision",
                "Decisión",
                &[
                    ("equivalent", "Son el mismo reporte"),
                    ("revoked", "Revocar la equivalencia anterior"),
                ],
            ),
            field("canonical_reading_id", "Lectura canónica", "number").optional(),
            reason(),
            field("evidence", "Evidencia", "textarea"),
        ],
        _ => vec![],
    }
}

fn history_gaps() -> Field {
    group("gaps","Tramos históricos sin ubicación conocida","list",vec![
        field("from","Desde (incluido)","date"),field("to","Hasta (excluido)","date"),
    ]).optional().help("Estos intervalos afectan al lote completo: no se atribuyen lecturas a ninguna cámara en ellos. No incluyen los 15 días obligatorios en 102. El final debe ser conocido y no posterior a hoy.")
}

pub async fn fields(op: &Operation, params: &BTreeMap<String, String>) -> laravel::Result<Vec<Field>> {
    Ok(form(op, params).await?.fields)
}

pub struct Form {
    pub fields: Vec<Field>,
    pub submit_label: Option<String>,
    pub description: Option<String>,
    pub blocked: bool,
}

pub async fn form(op: &Operation, params: &BTreeMap<String, String>) -> laravel::Result<Form> {
    let mut fields = schema(op.schema);
    let defaults = if op.method == "get" {
        json!({})
    } else {
        super::form_values::load(op, params).await?
    };
    if matches!(op.schema, "lot_revision" | "lot_edit") && defaults["managed_intake"] == true {
        fields.retain(|field| !matches!(field.name.as_str(), "created_on" | "reference_choices"));
    }
    let now = laravel::now().format("%Y-%m-%dT%H:%M:%S");
    let today = crate::actions::production_commands::today()?.to_string();
    constrain_dates(&mut fields, op.method != "get", &today);
    for field in &mut fields {
        if field.kind == "date" && field.required {
            field.value = json!(today);
        }
        if field.kind == "datetime-local" && field.required {
            let value = if matches!(field.name.as_str(), "from" | "received_from") {
                laravel::now().minus(24.hours()).format("%Y-%m-%dT%H:%M:%S")
            } else {
                now.clone()
            };
            field.value = json!(value.trim_end_matches('Z'));
        }
        if field.name == "code" && op.schema == "plan" {
            field.constraints.max_length = Some(100);
        }
    }
    if op.method != "get" && matches!(op.schema, "incident" | "incident_edit" | "management" | "action") {
        fields.push(
            field("_command_id", "Identificador de la operación", "hidden").value(laravel::str::uuid().to_string()),
        );
        if op.method == "patch" {
            fields.push(field("_revision", "Revisión actual", "hidden"));
        }
    }
    populate(&mut fields).await?;
    if op.method != "get" {
        fill(&mut fields, &defaults);
        for field in &mut fields {
            if matches!(
                field.name.as_str(),
                "expected_revision" | "expected_route_revision" | "expected_edit_revision"
            ) && op.schema != "resolution"
            {
                field.kind = "hidden".into();
            }
        }
    }
    if matches!(op.schema, "lot" | "lot_intake")
        && let Some(field) = fields.iter_mut().find(|f| f.name == "destination_id")
    {
        field.options = db::query!("SELECT jsonb_build_object('value',id::text,'label',name) FROM chambers WHERE kind='chamber' AND archived_at IS NULL AND code <> 'villarroya-01-01-102' ORDER BY code,id")
            .select_as().await?;
    }
    let blocked = defaults["published"] == true
        || op.schema == "version_edit" && defaults["editable"] == false
        || defaults["initial_stay_pending"] == true
        || defaults["managed_transition"] == true;
    let submit_label = if op.schema == "registration" {
        Some("Guardar datos conocidos".into())
    } else if op.schema == "registration_publication" {
        Some("Publicar recorrido y actualizar ocupación".into())
    } else if matches!(op.schema, "plan_edit" | "version_edit" | "version") {
        let revision = defaults["expected_revision"].as_i64().unwrap_or(0);
        Some(
            if op.schema == "version_edit" || op.schema == "plan_edit" && defaults["editable"] == true {
                format!("Guardar corrección en la versión {revision}")
            } else {
                format!("Publicar y aplicar la versión {}", revision + 1)
            },
        )
    } else {
        None
    };
    let description = if defaults["initial_stay_pending"] == true || defaults["managed_transition"] == true {
        Some("La estancia inicial en 102 y su traslado se gestionan automáticamente. Para corregir la entrada o la cámara siguiente, abre «Corregir entrada y destino inicial» en la ficha del lote; la fecha de salida se recalcula conjuntamente.".into())
    } else if op.schema == "lot_intake" {
        Some(format!(
            "Entrada en 102: {}. Salida de 102 / Entrada destino: {} (calculada). La estancia dura 15 días naturales de Madrid. Al corregir la entrada se recalcula la fecha conjunta de salida y entrada en destino; no se edita por separado.",
            super::display::date(defaults["received_on"].as_str().unwrap_or("No consta")),
            super::display::date(defaults["due_on"].as_str().unwrap_or("No consta"))
        ))
    } else if matches!(op.schema, "lot_revision" | "lot_edit") && defaults["managed_intake"] == true {
        Some("Corrige el código del lote. Para cambiar la fecha de entrada o la cámara siguiente, abre «Corregir entrada y destino inicial» en la ficha del lote.".into())
    } else if blocked {
        Some("Esta versión ya no admite corrección directa. Tu borrador puede conservarse para consultarlo, pero no se puede guardar en esta versión. Abre el plan actual para publicar los cambios en una nueva versión.".into())
    } else if matches!(op.schema, "registration" | "registration_publication") {
        None
    } else {
        submit_label.as_ref().map(|label| format!("{label}. Los cambios se aplican al guardar, conservando la antigüedad de los lotes y el historial anterior."))
    };
    Ok(Form {
        fields,
        submit_label,
        description,
        blocked,
    })
}

fn constrain_dates(fields: &mut [Field], write: bool, today: &str) {
    for field in fields {
        if write && matches!(field.name.as_str(), "created_on" | "occurred_on" | "received_on") {
            field.constraints.max = Some(today.into());
        }
        constrain_dates(&mut field.children, write, today);
    }
}

pub fn timestamp_value(field: &mut Field, value: &str) {
    let Ok(timestamp) = value.parse::<laravel::time::Timestamp>() else {
        field.value = json!(value);
        return;
    };
    let value = timestamp.to_string();
    if timestamp.subsec_nanosecond() % 1_000_000 != 0 {
        field.kind = "text".into();
        field.constraints.pattern =
            Some(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,6})?Z".into());
        field.constraints.max_length = Some(27);
        field.help = "Instante UTC con precisión de microsegundos: AAAA-MM-DDTHH:MM:SS.ffffffZ.".into();
        field.value = json!(value);
    } else {
        field.value = json!(value.trim_end_matches('Z'));
    }
}

fn fill(fields: &mut [Field], values: &Value) {
    for field in fields {
        let Some(value) = values.get(&field.name) else {
            continue;
        };
        if matches!(field.name.as_str(), "command_id" | "reason" | "_command_id") {
            continue;
        }
        if field.kind == "list" {
            if let Some(rows) = value.as_array() {
                field.rows = rows
                    .iter()
                    .map(|value| {
                        let mut children = field.children.clone();
                        fill(&mut children, value);
                        children
                    })
                    .collect();
            }
        } else if field.kind == "object" {
            field.value = value.clone();
            fill(&mut field.children, value);
        } else if field.kind == "datetime-local" {
            if let Some(value) = value.as_str() {
                timestamp_value(field, value);
            } else {
                field.value = Value::Null;
            }
        } else {
            field.value = if field.kind == "decimal" && value.is_number() {
                json!(value.to_string())
            } else {
                value.clone()
            };
        }
    }
}

pub async fn populate(fields: &mut [Field]) -> laravel::Result<()> {
    for field in fields {
        if field.kind == "lookup" {
            field.options = options(&field.name).await?;
        }
        if !field.children.is_empty() {
            Box::pin(populate(&mut field.children)).await?;
        }
    }
    Ok(())
}

pub async fn options(name: &str) -> laravel::Result<Vec<Value>> {
    let mut result: Vec<Value> = match name {
        "chamber" | "chamber_id" | "destination_id" => db::query!("SELECT jsonb_build_object('value',id::text,'label',name || CASE WHEN archived_at IS NULL THEN '' ELSE ' (archivada)' END) FROM chambers ORDER BY code,id").select_as().await?,
        "lot" | "lot_id" | "next_reference_lot_id" => db::query!("SELECT jsonb_build_object('value',id::text,'label',code) FROM effective_lots ORDER BY code,id").select_as().await?,
        "plan" => db::query!("SELECT jsonb_build_object('value',id::text,'label',name) FROM plans ORDER BY name,id").select_as().await?,
        "source_plan_id" => db::query!("SELECT jsonb_build_object('value',p.id::text,'label',p.name) FROM plans p WHERE p.archived_at IS NULL AND EXISTS(SELECT 1 FROM plan_versions v WHERE v.plan_id=p.id AND v.published_at IS NOT NULL) ORDER BY p.name,p.id").select_as().await?,
        "plan_version_id" => db::query!("SELECT jsonb_build_object('value',v.id::text,'label',p.name || ' · versión ' || v.revision || ' · ' || v.title) FROM plan_versions v JOIN plans p ON p.id=v.plan_id WHERE v.published_at IS NOT NULL ORDER BY p.name,v.revision DESC").select_as().await?,
        "sensor" => db::query!("SELECT jsonb_build_object('value',id::text,'label',name) FROM sensors ORDER BY name,id").select_as().await?,
        "source" | "source_id" => db::query!("SELECT jsonb_build_object('value',id::text,'label',name) FROM sources ORDER BY name,id").select_as().await?,
        "responsible_actor_id" => db::query!("SELECT jsonb_build_object('value',id::text,'label',label) FROM actors WHERE kind='person' ORDER BY label,id").select_as().await?,
        "incident" => db::query!("SELECT jsonb_build_object('value',i.id::text,'label',r.title) FROM incidents i JOIN LATERAL (SELECT title FROM incident_revisions WHERE incident_id=i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1) r ON true ORDER BY i.id DESC").select_as().await?,
        "portion" => db::query!("SELECT jsonb_build_object('value',p.id::text,'label',l.code || ' · ' || c.name || ' · ' || p.quantity::text || ' piezas') FROM lot_portions p JOIN effective_lots l ON l.id=p.lot_id JOIN chambers c ON c.id=p.chamber_id WHERE NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id) ORDER BY l.code,c.name,p.id").select_as().await?,
        "movement" | "movement_id" => db::query!("SELECT jsonb_build_object('value',m.movement_id::text,'label',l.code || ' · ' || to_char(m.occurred_on,'DD/MM/YYYY') || ' · ' || origin.name || ' → ' || COALESCE(destination.name,'Cancelado')) FROM effective_movements m JOIN effective_lots l ON l.id=m.lot_id JOIN lot_portions p ON p.id=m.input_portion_id JOIN chambers origin ON origin.id=p.chamber_id LEFT JOIN chambers destination ON destination.id=m.destination_id ORDER BY m.occurred_on DESC,m.movement_id DESC").select_as().await?,
        _ => vec![],
    };
    if name == "sensor" {
        for option in &mut result {
            if let Some(label) = option["label"].as_str() {
                option["label"] = json!(super::display::sensor_name(label));
            }
        }
    }
    Ok(result)
}

pub fn normalize(fields: &[Field], input: &mut serde_json::Map<String, Value>) {
    if fields.iter().any(|field| field.name == "view") && !input.contains_key("view") {
        input.insert("view".into(), json!("current"));
    }
    for field in fields {
        if field.kind == "list" {
            if !input.contains_key(&field.name) && field.name != "rules" {
                input.insert(field.name.clone(), json!([]));
            }
            if let Some(Value::Array(rows)) = input.get_mut(&field.name) {
                for row in rows {
                    if let Some(object) = row.as_object_mut() {
                        normalize(&field.children, object);
                    }
                }
            }
        } else if field.kind == "object" {
            if let Some(Value::Object(object)) = input.get_mut(&field.name) {
                normalize(&field.children, object);
                if !field.required && object.values().all(Value::is_null) {
                    input.insert(field.name.clone(), Value::Null);
                }
            }
        } else if matches!(field.kind.as_str(), "number" | "lookup")
            || matches!(
                field.name.as_str(),
                "before" | "after" | "before_command" | "before_setpoint"
            )
        {
            if let Some(Value::String(value)) = input.get(&field.name)
                && let Ok(number) = value.parse::<i64>()
            {
                input.insert(field.name.clone(), json!(number));
            }
        } else if field.name == "expected_editable"
            || field.kind == "select" && field.options.iter().any(|o| o["value"] == "false")
        {
            if let Some(Value::String(value)) = input.get(&field.name)
                && let Ok(boolean) = value.parse::<bool>()
            {
                input.insert(field.name.clone(), json!(boolean));
            }
        } else if field.kind == "datetime-local"
            && let Some(Value::String(value)) = input.get_mut(&field.name)
        {
            if value.len() == 16 {
                value.push_str(":00Z");
            } else if !value.ends_with('Z') && !value.contains('+') && value.len() >= 19 {
                value.push('Z');
            }
        }
    }
    if fields.iter().any(|field| field.name == "source_plan_id") {
        if input.get("title").is_some_and(Value::is_null) {
            input.remove("title");
        }
        if input.get("source_plan_id").is_some_and(|value| !value.is_null())
            && input
                .get("steps")
                .is_some_and(|value| value.as_array().is_some_and(Vec::is_empty))
        {
            input.remove("steps");
        }
    }
}

pub fn parameter(name: &str) -> Field {
    let label = match name {
        "lot" => "Lote",
        "chamber" => "Cámara",
        "sensor" => "Sensor",
        "plan" => "Plan",
        "source" => "Fuente",
        "revision" => "Revisión",
        "incident" => "Incidencia",
        "portion" => "Porción",
        "movement" => "Movimiento",
        "variant" => "Variante de lectura",
        "run" => "Evaluación",
        "action" => "Actuación",
        "resolution" => "Resolución",
        _ => name,
    };
    field(
        name,
        label,
        if matches!(
            name,
            "lot" | "chamber" | "sensor" | "plan" | "source" | "incident" | "portion" | "movement"
        ) {
            "lookup"
        } else if name == "action" {
            "text"
        } else {
            "number"
        },
    )
}
