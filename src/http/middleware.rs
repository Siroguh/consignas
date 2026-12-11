use crate::http::workspace::{forms, operations, presentation};
use crate::models::{ApiToken, User};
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
        let capabilities = user.as_ref().map(|u| json!({"catalogue":u.can_write_catalogue,"plans":u.can_write_plans,"production":u.can_write_production}));
        Ok(
            props! { user => user.map(|u| json!({"name":u.name,"email":u.email})), capabilities, navigation => presentation::navigation() },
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
    command_id: Option<String>,
    _command_id: Option<String>,
    _revision: Option<String>,
}

#[middleware]
pub async fn present_resource(
    Authenticated(token): Authenticated<ApiToken>,
    mut request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let home_assistant = request.path().starts_with("/api/home-assistant/workspace");
    let prefix = if home_assistant {
        "/api/home-assistant/workspace"
    } else {
        "/workspace"
    };
    let path = request.path().strip_prefix(prefix).unwrap_or("").to_string();
    let method = request.method().as_str().to_lowercase();
    let op = operations::find(&method, &path).or_abort(404)?;
    laravel::abort_unless(!home_assistant || !op.legacy(), 404)?;
    laravel::abort_unless(op.allowed(&token), 403)?;
    let params = op.parameters(&path).or_abort(404)?;
    let mut command_id = None;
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
            let title = presentation::heading(op.title, &params).await?;
            if home_assistant {
                return Ok(Json(json!({"kind":"form","phase":"input","title":title,
                    "description":"Elige los datos de la consulta. El cálculo se realiza en el servidor.",
                    "action":format!("/workspace{path}"),"method":"get","fields":fields}))
                .into_response());
            }
            return Ok(inertia::render("Form", props! { title, description => "Elige los datos de la consulta. El cálculo se realiza en el servidor.", action => format!("/workspace{path}"), method => "get", fields, back => "/operations" }).into_response());
        }
    } else {
        request.load_input().await?;
        let headers: FormHeaders = request.parse()?;
        command_id = headers.command_id.or_else(|| headers._command_id.clone());
        if home_assistant {
            laravel::abort_unless(
                command_id
                    .as_ref()
                    .is_some_and(|id| id.parse::<laravel::str::Uuid>().is_ok()),
                422,
            )?;
        }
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
    if !home_assistant && method != "get" && response.status().as_u16() == 409 {
        invalid!(conflict => "Los datos han cambiado o la operación entra en conflicto con el registro actual. Conserva tu borrador para revisarlo o descártalo y carga los datos actuales antes de guardar.");
    }
    if !home_assistant && method != "get" && response.status().as_u16() == 422 {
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
    if data["review_required"] == true {
        let content = presentation::present(&data["changes"], &path).await?;
        if home_assistant {
            return Ok(Json(json!({"kind":"review","title":"Revisar movimientos afectados",
                "content":content,"input":data["input"],
                "changes":data["changes"],"command_id":command_id,"action":format!("/workspace{path}"),"method":method})).into_response());
        }
        return Ok(inertia::render(
            "Review",
            props! { title => "Revisar movimientos afectados",
            content, input => data["input"].clone(),
            changes => data["changes"].clone(), action => format!("/workspace{path}"), method,
            back => op.url(&params,true).or_abort(500)? },
        )
        .into_response());
    }
    if method != "get" {
        let destination = presentation::destination(&op, &path, &data);
        if home_assistant {
            return Ok(Json(json!({"kind":"receipt","data":data,"destination":destination,
                "command_id":command_id,"action":format!("/workspace{path}"),"method":method}))
            .into_response());
        }
        inertia::flash("notice", "Operación guardada.")?;
        return Ok(Redirect::to(destination).into_response());
    }
    let mut content = presentation::present(&data, &path).await?;
    presentation::restrict_links(&mut content, &token);
    if data.get("current_version").is_some() {
        let mut view = presentation::plan_view(&data, &path, query.contains_key("on") || query.contains_key("at"));
        presentation::resolve(&mut view).await?;
        presentation::restrict_links(&mut view, &token);
        if home_assistant {
            return Ok(Json(json!({"kind":"resource","title":view["title"],"group":"Planes",
                "description":view["description"],"content":view["content"],"links":view["links"],
                "summary":view["summary"],"details":view["details"],"fields":[],"pagination":[],"data":data}))
            .into_response());
        }
        return Ok(inertia::render("Resource",props! { title => view["title"].clone(), group => "Planes", description => view["description"].clone(), content => view["content"].clone(), links => view["links"].clone(), summary => view["summary"].clone(), details => view["details"].clone(), fields => Vec::<Value>::new(), action => format!("/workspace{path}"), pagination => Vec::<Value>::new() }).into_response());
    }
    let summary = presentation::summary(&data);
    let title = presentation::heading(op.title, &params).await?;
    let description = presentation::description(&data).unwrap_or_else(|| presentation::page_description(&path).into());
    let mut links = presentation::links(&op, &params)
        .into_iter()
        .filter(|link| presentation::allowed_link(link, &token) && presentation::available_link(link, &data, &path))
        .collect::<Vec<_>>();
    if op.schema == "actions" {
        let mut filters = query.clone();
        filters.remove("before");
        let history = query.get("view").is_some_and(|view| view == "history");
        filters.insert("view".into(), if history { "current" } else { "history" }.into());
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(filters)
            .finish();
        links.push(json!({"label":if history {"Ver actuaciones vigentes"} else {"Ver historial de actuaciones"},"href":format!("/workspace{path}?{query}"),"write":false}));
    }
    presentation::restrict_intake_links(&mut content, &mut links).await?;
    let pagination = presentation::pagination(&data, &path, &query);
    if home_assistant {
        return Ok(Json(
            json!({"kind":"resource","title":title,"group":op.group,"content":content,
            "summary":summary,"description":description,"links":links,"fields":fields,
            "action":format!("/workspace{path}"),"pagination":pagination,"data":data}),
        )
        .into_response());
    }
    Ok(inertia::render("Resource", props! { title, group => op.group, content, summary, description, links, fields, action => format!("/workspace{path}"), pagination }).into_response())
}
