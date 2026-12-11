use std::collections::BTreeMap;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::workspace::{forms, operations, presentation};
use crate::models::ApiToken;

pub async fn index(Authenticated(token): Authenticated<ApiToken>) -> Json<Value> {
    let operations: Vec<_> = operations::all()
        .into_iter()
        .filter(|op| !op.legacy() && op.allowed(&token))
        .collect();
    Json(json!({"protocol_version":1,"operations":operations}))
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    Params(operation): Params<String>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let op = operations::all()
        .into_iter()
        .find(|op| op.id == operation && !op.legacy())
        .or_abort(404)?;
    laravel::abort_unless(op.allowed(&token), 403)?;
    let params: BTreeMap<String, String> = url::form_urlencoded::parse(request.uri().query().unwrap_or("").as_bytes())
        .into_owned()
        .collect();
    for (name, value) in &params {
        let valid = if name == "action" {
            value.parse::<laravel::str::Uuid>().is_ok()
        } else {
            value.parse::<i64>().is_ok_and(|id| id > 0)
        };
        laravel::abort_unless(op.path.contains(&format!("{{{name}}}")) && valid, 422)?;
    }
    let mut parameters: Vec<_> = op
        .path
        .split('/')
        .filter(|part| part.starts_with('{'))
        .map(|part| forms::parameter(part.trim_matches(['{', '}'])))
        .collect();
    if parameters.iter().any(|field| !params.contains_key(&field.name)) {
        forms::populate(&mut parameters).await?;
        for field in &mut parameters {
            if let Some(value) = params.get(&field.name) {
                field.value = json!(value);
            }
        }
        return Ok(Json(
            json!({"kind":"form","phase":"parameters","operation":op.id,"title":op.title,
            "fields":parameters,"method":"get","action":format!("/forms/{}",op.id)}),
        ));
    }
    let form = forms::form(&op, &params).await?;
    let title = presentation::heading(op.title, &params).await?;
    Ok(Json(
        json!({"kind":"form","phase":"input","operation":op.id,"title":title,
        "description":form.description.unwrap_or_else(||super::workspace::form_description(op.schema).into()),
        "fields":form.fields,"blocked":form.blocked,"submit_label":form.submit_label,
        "method":op.method,"action":op.url(&params,false).or_abort(422)?}),
    ))
}
