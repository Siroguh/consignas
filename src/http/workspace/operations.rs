use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Serialize)]
pub struct Operation {
    pub id: String,
    pub method: &'static str,
    pub path: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub schema: &'static str,
}

impl Operation {
    pub fn allowed(&self, token: &crate::models::ApiToken) -> bool {
        if self.method == "get" {
            return true;
        }
        match self.schema {
            "plan" | "version" | "plan_edit" | "version_edit" | "chamber_plan" | "calendar" => token.can_write_plans,
            "registration"
            | "registration_publication"
            | "history_knowledge"
            | "lot"
            | "lot_intake"
            | "lot_revision"
            | "lot_edit"
            | "movement"
            | "movement_revision"
            | "movement_edit"
            | "manual"
            | "withdrawal"
            | "incident"
            | "incident_edit"
            | "management"
            | "action" => token.can_write_production,
            _ => token.can_write_catalogue,
        }
    }

    pub fn legacy(&self) -> bool {
        self.path.contains("/plan-revisions")
            || self.path.ends_with("/plan-previews")
            || (self.method == "post"
                && matches!(self.path, "/lots/{lot}/revisions" | "/movements/{movement}/revisions"))
    }
    pub fn form_suffix(&self) -> &'static str {
        match self.method {
            "patch" => "/edit",
            "delete" => "/restore",
            _ => "/new",
        }
    }

    pub fn parameters(&self, path: &str) -> Option<BTreeMap<String, String>> {
        let expected: Vec<_> = self.path.trim_matches('/').split('/').collect();
        let actual: Vec<_> = path.trim_matches('/').split('/').collect();
        if expected.len() != actual.len() {
            return None;
        }
        let mut values = BTreeMap::new();
        for (expected, actual) in expected.into_iter().zip(actual) {
            if expected.starts_with('{') {
                if expected == "{action}" {
                    if actual.parse::<laravel::str::Uuid>().is_err() {
                        return None;
                    }
                } else if actual.parse::<i64>().ok().is_none_or(|id| id < 1) {
                    return None;
                }
                values.insert(expected.trim_matches(['{', '}']).into(), actual.into());
            } else if expected != actual {
                return None;
            }
        }
        Some(values)
    }

    pub fn url(&self, values: &BTreeMap<String, String>, form: bool) -> Option<String> {
        let mut path = self.path.to_string();
        for (key, value) in values {
            path = path.replace(&format!("{{{key}}}"), value);
        }
        if path.contains('{') {
            return None;
        }
        Some(format!(
            "/workspace{path}{}",
            if form && self.method != "get" {
                self.form_suffix()
            } else {
                ""
            }
        ))
    }
}

pub fn all() -> Vec<Operation> {
    let rows = [
        (
            "get",
            "/lot-registrations",
            "Registros pendientes e históricos",
            "Lotes",
            "before",
        ),
        (
            "post",
            "/lot-registrations",
            "Guardar datos de un lote",
            "Lotes",
            "registration",
        ),
        (
            "get",
            "/lot-registrations/{registration}",
            "Datos guardados del lote",
            "Lotes",
            "",
        ),
        (
            "patch",
            "/lot-registrations/{registration}",
            "Completar datos conocidos",
            "Lotes",
            "registration",
        ),
        (
            "get",
            "/lot-registrations/{registration}/revisions",
            "Historial de datos guardados",
            "Lotes",
            "before",
        ),
        (
            "post",
            "/lot-registrations/{registration}/publication",
            "Publicar recorrido confirmado",
            "Lotes",
            "registration_publication",
        ),
        (
            "get",
            "/lots/{lot}/history-knowledge",
            "Tramos pendientes del recorrido",
            "Lotes",
            "",
        ),
        (
            "patch",
            "/lots/{lot}/history-knowledge",
            "Actualizar tramos pendientes",
            "Lotes",
            "history_knowledge",
        ),
        ("get", "/lots", "Lotes", "Lotes", "page"),
        ("post", "/lots", "Registrar lote", "Lotes", "lot"),
        ("get", "/lots/{lot}", "Ficha del lote", "Lotes", ""),
        ("patch", "/lots/{lot}", "Corregir lote", "Lotes", "lot_revision"),
        ("get", "/lots/{lot}/intake", "Entrada y estancia inicial", "Lotes", ""),
        (
            "patch",
            "/lots/{lot}/intake",
            "Corregir entrada y destino inicial",
            "Lotes",
            "lot_intake",
        ),
        (
            "get",
            "/lots/{lot}/intake/revisions",
            "Correcciones de la entrada inicial",
            "Lotes",
            "before",
        ),
        (
            "get",
            "/lots/{lot}/intake/revisions/{revision}",
            "Revisión de la entrada inicial",
            "Lotes",
            "",
        ),
        (
            "get",
            "/lots/{lot}/portions",
            "Porciones y ubicación",
            "Lotes",
            "portions",
        ),
        ("get", "/lots/{lot}/trace", "Trazabilidad del lote", "Lotes", "trace"),
        ("get", "/lots/{lot}/route", "Recorrido del lote", "Lotes", ""),
        (
            "get",
            "/lots/{lot}/revisions",
            "Correcciones del lote",
            "Lotes",
            "before",
        ),
        (
            "get",
            "/lots/{lot}/revisions/{revision}",
            "Revisión del lote",
            "Lotes",
            "",
        ),
        (
            "post",
            "/lots/{lot}/revisions",
            "Corregir lote",
            "Lotes",
            "lot_revision",
        ),
        (
            "post",
            "/lot-portions/{portion}/movements",
            "Trasladar piezas",
            "Lotes",
            "movement",
        ),
        (
            "get",
            "/movements/{movement}/revisions",
            "Correcciones del movimiento",
            "Lotes",
            "before",
        ),
        ("get", "/movements/{movement}", "Ficha del movimiento", "Lotes", ""),
        (
            "patch",
            "/movements/{movement}",
            "Corregir o cancelar movimiento",
            "Lotes",
            "movement_revision",
        ),
        (
            "post",
            "/movements/{movement}/revisions",
            "Corregir o cancelar movimiento",
            "Lotes",
            "movement_revision",
        ),
        ("get", "/plans", "Planes", "Planes", "catalogue"),
        ("post", "/plans", "Crear plan", "Planes", "plan"),
        ("get", "/plans/{plan}", "Ficha del plan", "Planes", ""),
        (
            "get",
            "/plans/{plan}/versions",
            "Versiones publicadas",
            "Planes",
            "before",
        ),
        (
            "get",
            "/plans/{plan}/versions/{revision}",
            "Versión del plan",
            "Planes",
            "",
        ),
        (
            "post",
            "/plans/{plan}/versions",
            "Publicar versión del plan",
            "Planes",
            "version",
        ),
        ("get", "/chambers", "Cámaras", "Cámaras", "catalogue"),
        ("post", "/chambers", "Registrar cámara o almacén", "Cámaras", "chamber"),
        ("get", "/chambers/{chamber}", "Ficha de la cámara", "Cámaras", ""),
        (
            "patch",
            "/chambers/{chamber}",
            "Cambiar nombre de la cámara",
            "Cámaras",
            "chamber_edit",
        ),
        (
            "get",
            "/chambers/{chamber}/changes",
            "Cambios de la cámara",
            "Cámaras",
            "before",
        ),
        (
            "post",
            "/chambers/{chamber}/archive",
            "Archivar cámara",
            "Cámaras",
            "chamber_revision",
        ),
        (
            "delete",
            "/chambers/{chamber}/archive",
            "Restaurar cámara",
            "Cámaras",
            "chamber_revision",
        ),
        (
            "get",
            "/plans/{plan}/edits",
            "Historial de modificaciones",
            "Planes",
            "before",
        ),
        (
            "get",
            "/chambers/{chamber}/sensors",
            "Sensores de la cámara",
            "Cámaras",
            "chamber_sensors",
        ),
        ("get", "/chambers/{chamber}/plan", "Plan de la cámara", "Cámaras", ""),
        (
            "post",
            "/chambers/{chamber}/plan",
            "Crear y aplicar plan independiente",
            "Cámaras",
            "chamber_plan",
        ),
        (
            "patch",
            "/plans/{plan}",
            "Modificar y aplicar plan",
            "Planes",
            "plan_edit",
        ),
        (
            "patch",
            "/plans/{plan}/versions/{revision}",
            "Editar versión sin usar",
            "Planes",
            "version_edit",
        ),
        (
            "get",
            "/chambers/{chamber}/plan-revisions",
            "Calendarios de planes",
            "Cámaras",
            "before",
        ),
        (
            "get",
            "/chambers/{chamber}/plan-revisions/{revision}",
            "Revisión del calendario",
            "Cámaras",
            "",
        ),
        (
            "get",
            "/chambers/{chamber}/plan-revisions/{revision}/plan",
            "Plan de una revisión",
            "Cámaras",
            "on",
        ),
        (
            "get",
            "/chambers/{chamber}/plan-previews",
            "Prever etapa y límites",
            "Cámaras",
            "preview",
        ),
        (
            "post",
            "/chambers/{chamber}/plan-revisions",
            "Asignar calendario de planes",
            "Cámaras",
            "calendar",
        ),
        ("get", "/chambers/{chamber}/setpoint", "Consigna actual", "Cámaras", ""),
        (
            "get",
            "/chambers/{chamber}/setpoint-history",
            "Historial de consignas",
            "Cámaras",
            "before",
        ),
        (
            "get",
            "/chambers/{chamber}/manual-setpoints",
            "Consignas manuales",
            "Cámaras",
            "before",
        ),
        (
            "post",
            "/chambers/{chamber}/manual-setpoints",
            "Aplicar consigna manual",
            "Cámaras",
            "manual",
        ),
        (
            "post",
            "/chambers/{chamber}/manual-setpoint-withdrawals",
            "Retirar consigna manual",
            "Cámaras",
            "withdrawal",
        ),
        (
            "get",
            "/chambers/{chamber}/deviation-runs",
            "Evaluaciones de desviación",
            "Cámaras",
            "before",
        ),
        (
            "get",
            "/deviation-runs/{run}",
            "Detalle de la evaluación",
            "Cámaras",
            "",
        ),
        ("get", "/incidents", "Incidencias", "Incidencias", "incidents"),
        (
            "get",
            "/incidents/{incident}",
            "Ficha de la incidencia",
            "Incidencias",
            "",
        ),
        ("post", "/incidents", "Registrar incidencia", "Incidencias", "incident"),
        (
            "patch",
            "/incidents/{incident}",
            "Corregir incidencia",
            "Incidencias",
            "incident_edit",
        ),
        (
            "get",
            "/lots/{lot}/incidents",
            "Incidencias del lote",
            "Incidencias",
            "before",
        ),
        (
            "post",
            "/lots/{lot}/incidents",
            "Registrar incidencia del lote",
            "Incidencias",
            "incident_edit",
        ),
        (
            "get",
            "/incidents/{incident}/revisions",
            "Historial de la incidencia",
            "Incidencias",
            "before",
        ),
        (
            "patch",
            "/incidents/{incident}/management",
            "Gestionar incidencia",
            "Incidencias",
            "management",
        ),
        (
            "get",
            "/incidents/{incident}/actions",
            "Actuaciones",
            "Incidencias",
            "actions",
        ),
        (
            "post",
            "/incidents/{incident}/actions",
            "Registrar actuación",
            "Incidencias",
            "action",
        ),
        (
            "patch",
            "/incidents/{incident}/actions/{action}",
            "Corregir actuación",
            "Incidencias",
            "action",
        ),
        ("get", "/sensors", "Sensores", "Sensores", "sensors"),
        ("get", "/sensors/{sensor}", "Ficha del sensor", "Sensores", ""),
        ("post", "/sensors", "Registrar sensor", "Sensores", "sensor"),
        (
            "patch",
            "/sensors/{sensor}",
            "Cambiar nombre del sensor",
            "Sensores",
            "sensor_edit",
        ),
        (
            "post",
            "/sensors/{sensor}/archive",
            "Archivar sensor",
            "Sensores",
            "revision",
        ),
        (
            "delete",
            "/sensors/{sensor}/archive",
            "Restaurar sensor",
            "Sensores",
            "revision",
        ),
        (
            "get",
            "/sensors/{sensor}/changes",
            "Cambios del sensor",
            "Sensores",
            "before",
        ),
        (
            "get",
            "/sensors/{sensor}/readings",
            "Lecturas originales",
            "Sensores",
            "readings",
        ),
        (
            "get",
            "/sensors/{sensor}/reading-windows",
            "Mediciones de cinco minutos",
            "Sensores",
            "range",
        ),
        (
            "get",
            "/sensors/{sensor}/coverage",
            "Cobertura de lecturas",
            "Sensores",
            "range",
        ),
        (
            "get",
            "/sensors/{sensor}/deviations",
            "Calcular desviaciones",
            "Sensores",
            "deviations",
        ),
        (
            "get",
            "/sensors/{sensor}/processing",
            "Procesamiento del sensor",
            "Sensores",
            "",
        ),
        (
            "get",
            "/sensors/{sensor}/mappings",
            "Asignaciones a cámaras",
            "Sensores",
            "before",
        ),
        (
            "get",
            "/sensors/{sensor}/mappings/{revision}",
            "Revisión de la asignación",
            "Sensores",
            "",
        ),
        (
            "post",
            "/sensors/{sensor}/mappings",
            "Asignar sensor a cámaras",
            "Sensores",
            "mapping",
        ),
        (
            "get",
            "/reading-variants/{variant}/observations",
            "Interpretaciones de una lectura",
            "Sensores",
            "before",
        ),
        (
            "get",
            "/reading-variants/{variant}/observations/{revision}",
            "Revisión de la interpretación",
            "Sensores",
            "",
        ),
        (
            "post",
            "/reading-variants/{variant}/observations",
            "Corregir interpretación",
            "Sensores",
            "observation",
        ),
        (
            "get",
            "/sensors/{sensor}/identity-resolutions",
            "Resoluciones de identidad",
            "Sensores",
            "resolutions",
        ),
        (
            "post",
            "/sensors/{sensor}/identity-resolutions",
            "Resolver identidad de reportes",
            "Sensores",
            "resolution",
        ),
        (
            "get",
            "/report-identity-resolutions/{resolution}",
            "Detalle de la resolución",
            "Sensores",
            "",
        ),
        ("get", "/sources", "Fuentes de captura", "Captura", "catalogue"),
        ("get", "/sources/{source}", "Ficha de la fuente", "Captura", ""),
        (
            "get",
            "/sources/{source}/processing",
            "Procesamiento de la fuente",
            "Captura",
            "",
        ),
    ];
    rows.into_iter()
        .map(|(method, path, title, group, schema)| Operation {
            id: format!(
                "{method}-{}",
                path.trim_matches('/').replace(['{', '}'], "").replace('/', "-")
            ),
            method,
            path,
            title,
            group,
            schema,
        })
        .collect()
}

pub fn find(method: &str, path: &str) -> Option<Operation> {
    all()
        .into_iter()
        .find(|op| op.method == method && op.parameters(path).is_some())
}
