use laravel::time::{Dates, Timestamp, civil::Date};
use serde_json::Value;

pub fn label(key: &str) -> Option<&'static str> {
    Some(match key {
        "operations" => "Historial de operaciones",
        "lot" | "lots" => "Lotes",
        "chamber" | "chambers" => "Cámaras",
        "sensor" | "sensors" => "Sensores",
        "source" | "sources" => "Fuentes de captura",
        "plan" | "plans" => "Planes",
        "incident" | "incidents" => "Incidencias",
        "revisions" => "Historial de correcciones",
        "revision_id" => "Referencia interna de la revisión",
        "catalogue_revision" => "Revisión del catálogo",
        "lot_revision" => "Revisión del lote",
        "lot_revision_id" => "Referencia interna de la revisión del lote",
        "latest_command_id" => "Referencia de la última operación",
        "command_id" | "root_command_id" => "Referencia interna de la operación",
        "movement_id" => "Movimiento",
        "input_portion_id" => "Piezas de origen",
        "portion_id" | "parent_id" => "Porción de origen",
        "origin_id" | "origin_chamber_id" => "Cámara de origen",
        "reference_lot_id" | "next_reference_lot_id" => "Lote de referencia",
        "reference_choices" => "Elección del lote de referencia",
        "source_plan_id" => "Plan de origen",
        "step_id" => "Etapa",
        "plan_revision_id" => "Calendario del plan",
        "manual_id" | "active_manual_id" => "Consigna manual",
        "consumed_by" => "Operación que retiró estas piezas",
        "movement_count" => "Número de movimientos",
        "outputs" => "Distribución resultante",
        "branch" => "Destino de las piezas",
        "payload" => "Datos originales de la operación",
        "input" => "Datos de entrada",
        "definition" => "Datos corregidos",
        "snapshot" => "Condiciones registradas",
        "nominal" => "Condiciones del plan",
        "applied" => "Condiciones aplicadas",
        "reference_created_on" => "Fecha de origen del lote de referencia",
        "participant_count" => "Lotes presentes",
        "source_chamber_id" => "Cámara de origen",
        "input_quantity" => "Piezas de origen",
        "lot_code" => "Código del lote",
        "lot_created_on" => "Fecha de origen del lote",
        "managed_intake" => "Estancia inicial automática de 15 días",
        "assignment" => "Asignación del plan",
        "observation" => "Lectura interpretada",
        "reading_observed_at" => "Fecha de la lectura",
        "conflicted" | "effective_conflicted" => "Lecturas en conflicto",
        "variant_count" => "Versiones recibidas",
        "interpreted_variants" => "Lecturas interpretadas",
        "identity_resolution" => "Revisión de duplicados",
        "first_batch_processing" => "Procesamiento de la recepción",
        "attempts" => "Intentos",
        "last_error" => "Último error",
        "batches_by_state" => "Recepciones por estado",
        "pending_input_changes" => "Cambios pendientes de procesar",
        "quarantined_items" => "Lecturas apartadas para revisión",
        "batch_key_conflicts" => "Recepciones en conflicto",
        "recovery_conflicts" => "Conflictos de recuperación",
        "history_checkpoints" => "Seguimiento de recuperación del histórico",
        "last_capture_event" => "Último evento de captura",
        "evaluated_through" => "Evaluado hasta",
        "day_starts_at" => "Inicio del día",
        "day_ends_at" => "Fin del día",
        "effective_next_stage_on" => "Próximo cambio previsto",
        "next_assignment_boundary_at" => "Próximo cambio de plan",
        "ending" => "Finalización",
        "natural_stage" => "Etapa según la antigüedad",
        "origin_day" => "Fecha de origen",
        "step_count" => "Número de etapas",
        "interval_count" => "Periodos de aplicación",
        "result_count" => "Resultados",
        "reference_count" => "Lotes de referencia posibles",
        "raw_state" => "Valor original recibido",
        "raw_unit" => "Unidad original recibida",
        "source_timestamp" => "Fecha original de la fuente",
        "operation" => "Operación",
        "basis" => "Criterio de cálculo",
        "time_basis" => "Criterio de fechas",
        "actor_name" => "Autor",
        "updated_by" => "Última modificación por",
        "category_name" => "Categoría",
        "applicable" => "Aplicable",
        "is_current" => "Vigente",
        "change" => "Cambio registrado",
        "context" => "Contexto de la evaluación",
        "content" => "Datos conocidos",
        "results" => "Resultados",
        "processing" => "Procesamiento",
        "pending" => "Información pendiente",
        "running" => "En proceso",
        "completed" => "Completados",
        "failed" => "Con errores",
        "retry" => "Pendientes de reintento",
        "episodes" => "Periodos con desviación",
        "deviation" | "measured_deviation" => "Desviación detectada",
        "expected_limits" => "Límites esperados",
        "applied_limits" => "Límites aplicados",
        "covered_microseconds" => "Tiempo con lecturas",
        "missing_microseconds" => "Tiempo sin lecturas",
        "duration_microseconds" => "Duración",
        "threshold_microseconds" => "Duración límite",
        "within_range_microseconds" => "Tiempo dentro de los límites",
        "measured_outside_microseconds" => "Tiempo medido fuera de los límites",
        "assumed_outside_microseconds" => "Tiempo sin lecturas computado como desviación",
        "outside_microseconds" => "Tiempo total fuera de los límites",
        "threshold_reached_at" => "Momento en que se alcanzó el límite",
        "left_censored" => "El periodo empezó antes de la consulta",
        "right_censored" => "El periodo continúa después de la consulta",
        "max_silence_seconds" => "Silencio máximo admitido (segundos)",
        "unplaced_report_count" => "Lecturas sin fecha conocida",
        "calculated_at" => "Calculado el",
        "requested_from" => "Solicitado desde",
        "requested_to" => "Solicitado hasta",
        "coverage_note" => "Información sobre la recuperación",
        "item_count" => "Número de lecturas",
        "publication" => "Publicación",
        "setpoint" => "Consigna",
        "destination" => "Destino",
        "temperature_unit" => "Unidad de temperatura",
        "humidity_unit" => "Unidad de humedad",
        "latest_movement_revision" => "Última corrección del movimiento",
        "before" | "before_content" => "Datos anteriores",
        "after" | "after_content" => "Datos posteriores",
        "effective_on" => "Fecha de aplicación",
        "on" => "Fecha de consulta",
        "at" => "Instante de consulta",
        "from" => "Desde",
        "to" => "Hasta",
        "next_stage_on" => "Siguiente etapa",
        "age_days" => "Antigüedad (días)",
        "stage_day" | "day_in_step" => "Día de la etapa",
        "cause" => "Motivo del cambio",
        "mode" => "Cómputo",
        "duration_hours" => "Duración (horas)",
        "window_hours" => "Periodo de evaluación (horas)",
        "permitted_below" => "Tolerancia por debajo",
        "permitted_above" => "Tolerancia por encima",
        "minimum" => "Mínimo",
        "maximum" => "Máximo",
        "quantity_present" => "Piezas presentes",
        "quantity_unlocated" => "Piezas pendientes de localizar",
        "unknown_intervals" => "Tramos del recorrido pendientes",
        "history_knowledge" => "Información del recorrido",
        "registration" => "Registro del lote",
        "published_lot_id" => "Lote publicado",
        "received_quantity" => "Piezas recibidas",
        "current_distribution" => "Ubicación actual",
        "initial_destination_id" => "Primer destino",
        "incident_id" => "Incidencia",
        "action_id" => "Actuación",
        "sensor_name" => "Sensor",
        "chamber_name" => "Cámara",
        "reading_id" | "canonical_reading_id" => "Lectura",
        "left_reading_id" => "Primera lectura",
        "right_reading_id" => "Segunda lectura",
        "variant_id" => "Variante de lectura",
        "decision" => "Decisión",
        "evidence" => "Evidencia",
        "parse_error" => "Error de interpretación",
        "message" => "Información",
        "count" | "total" => "Total",
        "covered_seconds" => "Tiempo con lecturas (segundos)",
        "uncovered_seconds" => "Tiempo sin lecturas (segundos)",
        "coverage" => "Disponibilidad de lecturas",
        "gaps" => "Tramos desconocidos",
        "segments" => "Periodos evaluados",
        "deviations" => "Desviaciones",
        "started_at" => "Inicio",
        "finished_at" => "Finalización",
        "last_received_at" => "Última recepción",
        "last_observed_at" => "Última lectura",
        "processed_at" => "Procesado el",
        "accepted" => "Aceptadas",
        "rejected" => "Rechazadas",
        "duplicates" => "Duplicadas",
        "conflict" => "Conflicto",
        "enabled" | "active" => "Activo",
        "acknowledged" => "Confirmado",
        "batch_id" => "Referencia del paquete",
        "installation_key" => "Identificador de la instalación",
        "sealed_at" => "Cierre del registro",
        "movement_time_precision" => "Precisión de las fechas de movimiento",
        "setpoint_basis" => "Base del historial de consignas",
        _ => return None,
    })
}

pub fn date(value: &str) -> String {
    value
        .parse::<Date>()
        .map(|date| date.strftime("%d/%m/%Y").to_string())
        .unwrap_or_else(|_| value.into())
}

pub fn sensor_name(name: &str) -> String {
    let Some(entity) = name.strip_prefix("sensor.") else {
        return name.into();
    };
    let (place, metric) = if let Some(place) = entity.strip_suffix("_temperature") {
        (place, "Temperatura")
    } else if let Some(place) = entity.strip_suffix("_humidity") {
        (place, "Humedad")
    } else {
        return format!("Sensor · {}", entity.replace('_', " "));
    };
    let (prefix, rest) = if let Some(rest) = place.strip_prefix("camara_") {
        ("Cámara", rest)
    } else if let Some(rest) = place.strip_prefix("secadero_") {
        ("Secadero", rest)
    } else {
        return format!("{metric} · {}", place.replace('_', " "));
    };
    match rest.split_once('_') {
        Some((chamber, sensor)) => format!("{metric} · {prefix} {chamber} · sensor {}", sensor.replace('_', " ")),
        None => format!("{metric} · {prefix} {rest}"),
    }
}

pub fn text(key: &str, value: &Value) -> String {
    if value.is_null() {
        return match key {
            "duration_days" | "ends_on" | "ends_at" => "Sin fecha de fin",
            "archived_at" => "Activo",
            "responsible_actor_id" => "Sin asignar",
            "destination_id" | "chamber_id" | "plan_id" | "plan_version_id" => "Sin asignar",
            _ => "No consta",
        }
        .into();
    }
    if let Some(value) = value.as_bool() {
        return if value { "Sí" } else { "No" }.into();
    }
    let raw = value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string());
    if matches!(key, "name" | "sensor_name") {
        return sensor_name(&raw);
    }
    if key == "reason" && raw == "Automatic transfer after 15 calendar days in chamber 102" {
        return "Traslado automático tras 15 días naturales en la cámara 102".into();
    }
    if key.ends_with("_microseconds")
        && let Some(microseconds) = value.as_i64().filter(|v| *v >= 0)
    {
        let seconds = microseconds / 1_000_000;
        let fraction = microseconds % 1_000_000;
        return format!(
            "{} h {} min {}{} s",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60,
            if fraction == 0 {
                String::new()
            } else {
                format!(",{fraction:06}").trim_end_matches('0').into()
            }
        );
    }
    if key.ends_with("_on")
        || matches!(key, "on" | "date" | "origin_day")
        || matches!(key, "from" | "to") && raw.parse::<Date>().is_ok()
    {
        return date(&raw);
    }
    if (key.ends_with("_at")
        || matches!(
            key,
            "at" | "from" | "to" | "evaluated_through" | "requested_from" | "requested_to"
        ))
        && let Ok(timestamp) = raw.parse::<Timestamp>()
        && let Ok(local) = timestamp.in_tz("Europe/Madrid")
    {
        return format!("{} (Madrid)", local.format("%d/%m/%Y %H:%M:%S"));
    }
    if matches!(
        key,
        "quantity"
            | "initial_quantity"
            | "unfinished_quantity"
            | "quantity_present"
            | "numeric_value"
            | "temperature_min"
            | "temperature_max"
            | "humidity_min"
            | "humidity_max"
            | "minimum"
            | "maximum"
            | "permitted_below"
            | "permitted_above"
            | "duration_hours"
            | "window_hours"
    ) {
        return decimal(&raw);
    }
    if matches!(
        key,
        "kind"
            | "status"
            | "state"
            | "fact_status"
            | "metric"
            | "unit"
            | "cause"
            | "mode"
            | "certainty"
            | "quality"
            | "value_status"
            | "branch"
            | "decision"
            | "origin"
            | "operation"
            | "time_basis"
            | "fact_basis"
    ) {
        return term(&raw).unwrap_or(&raw).into();
    }
    raw
}

fn decimal(raw: &str) -> String {
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.trim_start_matches('-').is_empty()
        || !whole.trim_start_matches('-').bytes().all(|c| c.is_ascii_digit())
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return raw.into();
    }
    let fraction = fraction.trim_end_matches('0');
    let mut grouped = String::new();
    for (index, ch) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) && whole.as_bytes()[index - 1] != b'-' {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    if !fraction.is_empty() {
        grouped.push(',');
        grouped.push_str(fraction);
    }
    grouped
}

pub fn term(value: &str) -> Option<&'static str> {
    Some(match value {
        "pieces" => "Piezas",
        "temperature" => "Temperatura",
        "humidity" => "Humedad",
        "chamber" => "Cámara",
        "storage" => "Almacén",
        "terminal" => "Destino final",
        "receive" => "Entrada de lote",
        "move" => "Traslado de piezas",
        "automatic_intake_transfer" => "Traslado automático tras 15 días en 102",
        "receive_intake" => "Entrada en 102",
        "synchronized" => "Actualización automática",
        "automatic" => "Automático",
        "unassigned" => "Sin plan asignado",
        "received_at" => "Fecha de recepción",
        "observed_at" => "Fecha de la lectura",
        "correct_lot" => "Corrección del lote",
        "correct_movement" => "Corrección del movimiento",
        "register_history" | "historical_registration" => "Registro de recorrido histórico",
        "position_confirmation" => "Presencia confirmada; fecha física del traslado desconocida",
        "declared_movement" => "Traslado declarado",
        "unknown_route" => "Recorrido desconocido; evaluación pendiente",
        "lot_received" => "Entrada de lote",
        "lot_corrected" => "Corrección del lote",
        "movement_corrected" => "Corrección de movimiento",
        "lot_moved" => "Traslado de lote",
        "manual_applied" => "Aplicación de consigna manual",
        "manual_withdrawn" => "Retirada de consigna manual",
        "plan_calendar_changed" => "Cambio del calendario del plan",
        "correct_intake" | "correct_lot_intake" => "Corrección de entrada y destino",
        "manual" => "Consigna manual",
        "withdraw" => "Retirada de consigna manual",
        "open" => "Abierta",
        "following" => "En seguimiento",
        "closed" => "Cerrada",
        "pending" => "Pendiente",
        "transferred" => "Trasladado",
        "completed" => "Completado",
        "published" => "Publicado",
        "draft" => "Borrador",
        "corrected" => "Vigente",
        "cancelled" => "Cancelado",
        "confirmed" => "Confirmada",
        "uncertain" => "Por confirmar",
        "recorded" => "Registrada",
        "disputed" => "En revisión",
        "numeric" => "Lectura válida",
        "unknown" => "Desconocido",
        "unavailable" => "No disponible",
        "invalid" => "No válido",
        "continuous" => "Continuo",
        "cumulative" => "Acumulado",
        "moved" => "Trasladadas",
        "remainder" => "Permanecen en origen",
        "restored" => "Restituidas al origen",
        "equivalent" => "Mismo reporte",
        "revoked" => "Equivalencia revocada",
        "plan_changed" => "Cambio de plan",
        "stage_changed" => "Cambio de etapa",
        "reference_departed" => "Salida del lote de referencia",
        "empty" => "Cámara vacía",
        "replaced" => "Sustituida",
        "withdrawn" => "Retirada",
        "scheduled" => "Programado",
        "system" => "Automático",
        "person" => "Persona",
        "valid" | "ok" => "Correcto",
        "failed" => "Error",
        "processing" => "En proceso",
        "no_plan" => "Sin plan asignado",
        "no_readings" => "Sin lecturas",
        "covered" => "Con lecturas",
        "missing" => "Sin lecturas",
        "within" | "within_range" => "Dentro de los límites",
        "outside" | "out_of_range" => "Fuera de los límites",
        "below" => "Por debajo del mínimo",
        "above" => "Por encima del máximo",
        "note" => "Nota",
        "manual_note" => "Nota manual",
        "setpoint_deviation" => "Desviación de consigna",
        "measured_deviation" => "Desviación medida",
        "active" => "Activa",
        "superseded" => "Sustituida por una revisión posterior",
        _ => return None,
    })
}
