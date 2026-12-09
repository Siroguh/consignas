use crate::http::workspace::{forms, operations, presentation};
use crate::models::User;
use http_body_util::BodyExt;
use laravel::http::{Method, Next, middleware};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        Ok(
            props! { user => user.map(|u| json!({"name":u.name,"email":u.email})), navigation => presentation::navigation() },
        )
    }
    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }
}

#[laravel::input]
struct FormHeaders {
    _command_id: Option<String>,
    _revision: Option<String>,
}

#[middleware]
pub async fn present_resource(mut request: Request, next: Next) -> laravel::Result<Response> {
    let path = request.path().strip_prefix("/workspace").unwrap_or("").to_string();
    let method = request.method().as_str().to_lowercase();
    let op = operations::find(&method, &path).or_abort(404)?;
    let params = op.parameters(&path).or_abort(404)?;
    let mut fields = if method == "get" {
        forms::fields(&op, &params).await?
    } else {
        vec![]
    };
    let query: std::collections::BTreeMap<String, String> =
        url::form_urlencoded::parse(request.uri().query().unwrap_or("").as_bytes())
            .into_owned()
            .collect();
    if request.method() == Method::GET {
        for field in &mut fields {
            if let Some(value) = query.get(&field.name) {
                if field.kind == "datetime-local" {
                    forms::timestamp_value(field, value);
                } else {
                    field.value = json!(value);
                }
            }
        }
        let needs_query = fields.iter().any(|f| {
            f.required
                && !query.contains_key(&f.name)
                && matches!(f.kind.as_str(), "date" | "datetime-local" | "decimal")
        }) || op.schema == "preview" && !query.contains_key("revision");
        if needs_query {
            return Ok(inertia::render("Form", props! { title => op.title, description => "Elige los datos de la consulta. El cálculo se realiza en el servidor.", action => format!("/workspace{path}"), method => "get", fields, back => "/operations" }).into_response());
        }
    } else {
        request.load_input().await?;
        let headers: FormHeaders = request.parse()?;
        if let Some(key) = headers._command_id {
            request
                .headers_mut()
                .insert("idempotency-key", key.parse().map_err(|_| laravel::abort(422))?);
        }
        if let Some(revision) = headers._revision {
            request
                .headers_mut()
                .insert("if-match", revision.parse().map_err(|_| laravel::abort(422))?);
        }
    }
    let schema = forms::schema(op.schema);
    request.transform_input(move |input| {
        forms::normalize(&schema, input);
        input.remove("_command_id");
        input.remove("_revision");
    });
    let response = next.run(request).await;
    if method != "get" && response.status().as_u16() == 409 {
        invalid!(form => "Los datos han cambiado o la operación entra en conflicto con el registro actual. Revisa la ficha y vuelve a abrir el formulario antes de guardar.");
    }
    if method != "get" && response.status().as_u16() == 422 {
        invalid!(form => "No se puede guardar con estos datos. Revisa los valores, las fechas y las revisiones indicadas.");
    }
    if !response.status().is_success()
        || !response
            .headers()
            .get("content-type")
            .is_some_and(|h| h.to_str().unwrap_or("").starts_with("application/json"))
    {
        return Ok(response);
    }
    let bytes = response
        .into_http()
        .into_body()
        .collect()
        .await
        .map_err(|_| laravel::abort(500))?
        .to_bytes();
    let data: Value = serde_json::from_slice(&bytes)?;
    if method != "get" {
        inertia::flash("notice", "Operación guardada.")?;
        let destination = presentation::destination(&op, &path, &data);
        return Ok(Redirect::to(destination).into_response());
    }
    let content = presentation::content(&data, &path);
    if data.get("current_version").is_some() {
        let view = presentation::plan_view(&data, &path);
        return Ok(inertia::render("Resource",props! { title => view["title"].clone(), group => "Planes", description => view["description"].clone(), content => view["content"].clone(), links => view["links"].clone(), summary => view["summary"].clone(), details => view["details"].clone(), fields => Vec::<Value>::new(), action => format!("/workspace{path}"), pagination => Vec::<Value>::new() }).into_response());
    }
    let summary = presentation::summary(&data);
    let links = presentation::links(&op, &params);
    let pagination = presentation::pagination(&data, &path, &query);
    Ok(inertia::render("Resource", props! { title => op.title, group => op.group, content, summary, links, fields, action => format!("/workspace{path}"), pagination }).into_response())
}
