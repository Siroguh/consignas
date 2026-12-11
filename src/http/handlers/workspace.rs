use crate::http::workspace::{forms, operations, presentation};
use crate::models::{ApiToken, CataloguePolicy};
use laravel::{
    db,
    inertia::{self, Page, props},
    prelude::*,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[laravel::auth::page(home)]
pub async fn index() -> laravel::Result<Page> {
    let summary = db::query!("SELECT jsonb_build_object('lots',(SELECT count(*) FROM lots),'plans',(SELECT count(*) FROM plans WHERE archived_at IS NULL),'chambers',(SELECT count(*) FROM chambers WHERE archived_at IS NULL),'sensors',(SELECT count(*) FROM sensors WHERE archived_at IS NULL))").scalar::<Value>().await?;
    Ok(inertia::render("Home", props! { summary }))
}

pub async fn account() -> Page {
    inertia::render("Account", ())
}

pub async fn operations(Authenticated(token): Authenticated<ApiToken>) -> Page {
    let operations: Vec<_> = operations::all()
        .into_iter()
        .filter(|op| !op.legacy() && op.allowed(&token))
        .map(|op| json!({"title":op.title,"group":op.group,"method":op.method,"href":format!("/operations/{}",op.id)}))
        .collect();
    inertia::render("Operations", props! { operations })
}

pub async fn create(Authenticated(token): Authenticated<ApiToken>, request: Request) -> laravel::Result<Page> {
    let path = request.path();
    let (op, params) = if let Some(id) = path.strip_prefix("/operations/") {
        let op = operations::all().into_iter().find(|op| op.id == id).or_abort(404)?;
        laravel::abort_unless(op.allowed(&token), 403)?;
        let mut fields: Vec<_> = op
            .path
            .split('/')
            .filter(|s| s.starts_with('{'))
            .map(|s| forms::parameter(s.trim_matches(['{', '}'])))
            .collect();
        if !fields.is_empty() {
            forms::populate(&mut fields).await?;
            return Ok(inertia::render(
                "Form",
                props! { title => op.title, description => "Selecciona el registro con el que quieres trabajar.", fields, action => format!("/operations/{id}/open"), method => "get", back => "/operations" },
            ));
        }
        (op, BTreeMap::new())
    } else {
        let path = path.strip_prefix("/workspace").or_abort(404)?;
        operations::all()
            .into_iter()
            .filter(|op| op.method != "get")
            .find_map(|op| {
                let resource = path.strip_suffix(op.form_suffix())?;
                let params = op.parameters(resource)?;
                Some((op, params))
            })
            .or_abort(404)?
    };
    laravel::abort_unless(op.allowed(&token), 403)?;
    let form = forms::form(&op, &params).await?;
    let fields = form.fields;
    let submit_label = form.submit_label;
    let blocked = form.blocked;
    let description = form.description.unwrap_or_else(|| form_description(op.schema).into());
    let action = op.url(&params, false).or_abort(404)?;
    let title = presentation::heading(op.title, &params).await?;
    Ok(inertia::render(
        "Form",
        props! { title, description, submit_label, blocked, fields, action, method => op.method, back => "/operations" },
    ))
}

pub(crate) fn form_description(schema: &str) -> &'static str {
    match schema {
        "registration" => {
            "Puedes dejar vacíos los datos desconocidos. Guardar conserva la información y su historial; todavía no crea ocupación, consignas ni incidencias. Completa la distribución actual antes de publicar."
        }
        "registration_publication" => {
            "Publica los hechos guardados en una sola operación, conserva los tramos desconocidos y actualiza las consignas únicamente con la distribución final confirmada. La evaluación histórica se ejecutará después con los planes y lecturas efectivos."
        }
        "history_knowledge" => {
            "Indica todos los tramos que siguen pendientes. Quitar un tramo afirma que su recorrido ya se conoce; registra antes los movimientos que lo aclaren. Las revisiones anteriores se conservan."
        }
        "calendar" => {
            "Publica el calendario completo de aplicación. Los periodos anteriores se conservan en el historial."
        }
        "mapping" => "Indica todos los periodos de asignación de este sensor. Las fechas y horas se expresan en UTC.",
        "version" => {
            "Al publicar, esta versión se aplica inmediatamente a los lotes de la cámara, conservando su antigüedad. El historial anterior se mantiene."
        }
        "plan_edit" => {
            "Los cambios crean y aplican una nueva versión desde este instante, aunque todavía no haya lotes registrados. Las condiciones históricas se conservan y los lotes mantienen su antigüedad."
        }
        "version_edit" => {
            "Las versiones publicadas conservan su contenido. Vuelve al plan y elige Modificar y aplicar plan para publicar una nueva versión."
        }
        "chamber_plan" => {
            "Crea un plan desde cero indicando título y etapas, o copia un plan existente dejando título y etapas vacíos. El plan será independiente y se aplicará a esta cámara al guardar."
        }
        "movement_revision" => {
            "Indica la corrección y, cuando corresponda, cómo quedan los movimientos posteriores. Para cancelar, deja destino y cantidad vacíos."
        }
        "lot" | "lot_intake" => {
            "Todos los lotes entran en la cámara 102 y permanecen 15 días naturales según el calendario de Madrid. La salida de la 102 y la entrada en la cámara de destino tienen la misma fecha, calculada por el servidor; no se editan por separado."
        }
        "movement" => {
            "Indica cuántas piezas salen de esta porción y cuál es su destino. El servidor conserva el recorrido del lote."
        }
        _ => "Completa los campos. Los cambios se validan y registran en el servidor.",
    }
}

pub async fn show(Authenticated(token): Authenticated<ApiToken>, request: Request) -> laravel::Result<Redirect> {
    let id = request
        .path()
        .strip_prefix("/operations/")
        .and_then(|p| p.strip_suffix("/open"))
        .or_abort(404)?;
    let op = operations::all().into_iter().find(|op| op.id == id).or_abort(404)?;
    laravel::abort_unless(op.allowed(&token), 403)?;
    let values: BTreeMap<String, String> = url::form_urlencoded::parse(request.uri().query().unwrap_or("").as_bytes())
        .into_owned()
        .collect();
    for (name, value) in &values {
        let valid = if name == "action" {
            value.parse::<laravel::str::Uuid>().is_ok()
        } else {
            value.parse::<i64>().is_ok_and(|id| id > 0)
        };
        if !op.path.contains(&format!("{{{name}}}")) || !valid {
            return Err(laravel::abort(422));
        }
    }
    Ok(Redirect::to(op.url(&values, true).or_abort(422)?))
}

pub async fn capture(Authenticated(token): Authenticated<ApiToken>) -> laravel::Result<Page> {
    token.authorize(CataloguePolicy::read, ()).await?;
    let source = laravel::config()
        .section::<crate::config::services::HomeAssistant>()
        .source_id;
    let catalogue = if let Some(id) = source {
        super::ingestion_sources::show(Authenticated(crate::http::guards::IngestionSource { id }))
            .await?
            .0
    } else {
        json!({"message":"No hay una fuente de captura configurada en este entorno."})
    };
    let content = presentation::present(&catalogue, "/sources").await?;
    Ok(inertia::render(
        "Capture",
        props! { content, configured => source.is_some(), can_write => token.can_write_catalogue, version => laravel::VERSION },
    ))
}

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
pub struct CaptureUpload {
    #[validate(max_kilobytes(1024))]
    file: laravel::http::UploadedFile,
}

pub async fn store_capture(
    Params(kind): Params<String>,
    Valid(input): Valid<CaptureUpload>,
) -> laravel::Result<Redirect> {
    let source = laravel::config()
        .section::<crate::config::services::HomeAssistant>()
        .source_id
        .or_abort(422)?;
    let bytes = input.file.bytes().await?;
    let receipt = match kind.as_str() {
        "batches" => crate::actions::ingestion::receive(source, &bytes).await?,
        "history-pages" => crate::actions::recovery::page(source, &bytes).await?,
        "capture-events" => crate::actions::recovery::event(source, &bytes).await?,
        _ => return Err(laravel::abort(404)),
    };
    if receipt.conflict {
        laravel::validation::invalid!(file => "El reporte entra en conflicto con una recepción anterior. Se ha conservado la evidencia.");
    }
    inertia::flash("notice", "Reporte recibido y guardado.")?;
    inertia::flash("receipt", presentation::present(&receipt.body, "").await?)?;
    Ok(Redirect::to("/capture"))
}
