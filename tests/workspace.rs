use app::models::User;
use laravel::{db, model::update, str, testing::prelude::*};

#[laravel::test]
fn incident_relations_link_to_their_own_resources() {
    let content = app::http::workspace::presentation::content(
        &json!({"data":[{"id":91,"title":"Incidencia","lots":[{"id":7,"code":"L-7"}]}]}),
        "/incidents",
    );
    let encoded = serde_json::to_string(&content).unwrap();
    assert!(encoded.contains("\"href\":\"/workspace/incidents/91\""));
    assert!(encoded.contains("\"href\":\"/workspace/lots/7\""));
    assert!(!encoded.contains("\"href\":\"/workspace/incidents/7\""));
}

#[laravel::test]
fn historical_chamber_plans_link_to_the_resolved_versions_owner() {
    let view = app::http::workspace::presentation::plan_view(
        &json!({"chamber_id":5,"plan":{"id":9,"name":"Plan actual","chamber_id":5},"current_version":{"plan_id":2,"revision":3,"title":"Plan histórico","editable":false,"steps":[]}}),
        "/chambers/5/plan",
        true,
    );
    assert_eq!(view["title"], "Plan histórico");
    let links = view["links"].as_array().unwrap();
    assert!(links.iter().all(|link| link["write"] == false));
    assert!(links.iter().any(|link| link["href"] == "/workspace/plans/2/versions/3"));
    assert!(links.iter().any(|link| link["href"] == "/workspace/chambers/5/plan"));
}

async fn operator(write: bool) -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    let id = i64::try_from(user.id).unwrap();
    let actor =
        db::query!("INSERT INTO actors(kind,user_id,label) VALUES ('person',{id},'Operador de prueba') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap();
    update!(user {
        actor_id: Some(actor),
        can_write_catalogue: write,
        can_write_plans: write,
        can_write_production: write
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn historical_registration_forms_save_partial_data_and_review_descendant_changes(
    app: Application,
) -> laravel::Result<()> {
    app.travel_to("2026-12-10T10:00:00Z".parse::<laravel::time::Timestamp>()?);
    let user = operator(true).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-407'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let next = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get("/workspace/lot-registrations/new")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Form")
        .equals("submit_label", "Guardar datos conocidos");
    app.post("/workspace/lot-registrations").acting_as(&user).json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Datos parciales","document":{"code":"UI-HISTORY"}}))
        .header("accept","text/html").await.assert_redirect();
    app.assert_database_count("lots", 0).await;
    let id = db::query!("SELECT id FROM lot_registrations")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch(format!("/workspace/lot-registrations/{id}")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Completar hechos","document":{"code":"UI-HISTORY","quantity":"100","received_on":"2026-11-12","destination_id":destination,"current_confirmed":true,
            "movements":[{"input":"intake","quantity":"40","destination_id":next,"occurred_on":"2026-12-01"}]}}))
        .header("accept","text/html").await.assert_redirect();
    app.post(format!("/workspace/lot-registrations/{id}/publication"))
        .acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":2,"reason":"Confirmar distribución"}))
        .header("accept", "text/html")
        .await
        .assert_redirect();
    let lot = db::query!("SELECT lot_id FROM lot_registration_publications WHERE registration_id={id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let route = app::actions::movement_replay::route_revision(lot).await?;
    let path = format!("/workspace/lots/{lot}/intake");
    let mut input = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route,"received_on":"2026-11-13","reason":"Corregir fecha inicial"});
    let preview = app
        .patch(&path)
        .acting_as(&user)
        .json(input.clone())
        .header("x-inertia", "true")
        .await;
    preview
        .assert_inertia()
        .component("Review")
        .equals("action", path.clone())
        .has("changes.movements");
    app.assert_database_count("lot_intake_revisions", 0).await;
    input["reviewed_changes"] = preview.json()["props"]["changes"].clone();
    app.patch(&path)
        .acting_as(&user)
        .json(input)
        .header("accept", "text/html")
        .await
        .assert_redirect_to(format!("/workspace/lots/{lot}"));
    app.assert_database_count("lot_intake_revisions", 1).await;
    Ok(())
}

fn readable_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(object) => object
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "technical" | "href" | "title"))
            .map(|(_, value)| readable_text(value))
            .collect::<Vec<_>>()
            .join(" "),
        serde_json::Value::Array(values) => values.iter().map(readable_text).collect::<Vec<_>>().join(" "),
        serde_json::Value::String(value) => value.clone(),
        _ => String::new(),
    }
}

#[laravel::test]
async fn lot_screens_show_names_dates_and_human_history_without_changing_the_api(
    app: Application,
) -> laravel::Result<()> {
    use app::actions::api_tokens;
    use serde_json::Value;
    let user = operator(true).await?;
    app.travel_to("2026-12-11T12:00:00Z".parse::<laravel::time::Timestamp>()?);
    let chamber = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-408'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(user.actor_id.unwrap(), "Pantallas", true, true, true, 1).await?;
    let response = app.post("/api/lots").token(&token).json(json!({"command_id":str::uuid(),"code":"2026/472601","quantity":"775","occurred_on":"2026-11-19","destination_id":chamber,"reason":"Recepción revisada"})).await;
    response.assert_ok();
    let lot = response.json()["lot_id"].as_i64().unwrap();
    app::actions::lot_intakes::transfer_due(lot).await?;
    app.get(format!("/workspace/lots/{lot}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("title", "Ficha del lote · 2026/472601")
        .satisfies("content", |content: Value| {
            let visible = readable_text(&content);
            visible.contains("408 Postsalado")
                && visible.contains("102 Salado")
                && visible.contains("Operador de prueba")
                && visible.contains("19/11/2026")
                && visible.contains("04/12/2026")
                && !visible.contains("revision id")
                && !visible.contains("Identificador")
                && !visible.contains("2026-11-19")
        });
    for (suffix, expected) in [
        ("portions", "408 Postsalado"),
        ("route", "408 Postsalado"),
        ("trace", "Entrada de lote"),
    ] {
        app.get(format!("/workspace/lots/{lot}/{suffix}"))
            .acting_as(&user)
            .await
            .assert_inertia()
            .satisfies("content", |content: Value| {
                let visible = readable_text(&content);
                visible.contains(expected)
                    && visible.contains("775")
                    && !visible.contains("payload")
                    && !visible.contains("command id")
                    && !visible.contains("Identificador")
            });
    }
    app.get(format!("/api/lots/{lot}/intake"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.destination_id", chamber)
        .assert_json_path("data.received_on", "2026-11-19")
        .assert_json_path("data.due_on", "2026-12-04");
    Ok(())
}

#[laravel::test]
async fn catalogues_and_forms_use_business_names_and_preserve_resource_links(app: Application) -> laravel::Result<()> {
    use serde_json::Value;
    let user = operator(true).await?;
    app.get("/workspace/chambers")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            let visible = readable_text(&content);
            visible.contains("408 Postsalado")
                && !visible.contains("villarroya-01-01")
                && !visible.contains("Identificador")
                && !visible.contains("catalogue revision")
                && content["rows"].as_array().unwrap().iter().all(|row| {
                    row["href"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("/workspace/chambers/"))
                })
        });
    app.get("/workspace/lots/new")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields.iter().find(|field| field["name"] == "destination_id").unwrap()["options"]
                .as_array()
                .unwrap()
                .iter()
                .any(|option| option["label"] == "408 Postsalado" && option["value"].is_string())
        });
    let source_key = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key,name) VALUES ({source_key},'Captura de fábrica') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    app.post("/workspace/sensors").acting_as(&user).json(json!({"command_id":str::uuid(),"source_id":source,"entity_key":"sensor.postsala","metric":"temperature","name":"Temperatura postsalado","reason":"Alta"})).header("accept","text/html").await.assert_redirect();
    app.get("/workspace/sensors")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            let visible = readable_text(&content);
            visible.contains("Temperatura postsalado")
                && visible.contains("Captura de fábrica")
                && !visible.contains("sensor.postsala")
        });
    Ok(())
}

#[laravel::test]
fn display_preserves_codes_prose_decimal_precision_and_local_calendar_dates() {
    let content = app::http::workspace::presentation::content(
        &json!({
            "code":"000123", "reason":"open", "created_on":"2026-03-29",
            "recorded_at":"2026-03-29T01:30:00Z", "quantity":"9007199254740993",
            "temperature_min":"-12.345678900", "ends_on":null,
            "command_id":"bff7d32a-759b-4b90-ac7d-31a8373b9c9b"
        }),
        "/lots",
    );
    let visible = readable_text(&content);
    assert!(visible.contains("000123"));
    assert!(visible.contains("open"));
    assert!(visible.contains("29/03/2026 03:30:00 (Madrid)"));
    assert!(visible.contains("9.007.199.254.740.993"));
    assert!(visible.contains("-12,3456789"));
    assert!(visible.contains("Sin fecha de fin"));
    assert!(!visible.contains("bff7d32a"));
    assert!(content["technical"].to_string().contains("bff7d32a"));
    let sensors = app::http::workspace::presentation::content(
        &json!([
            {"name":"sensor.camara_413_2_temperature","metric":"temperature"},
            {"name":"Sonda norte","metric":"humidity"}
        ]),
        "/sensors",
    );
    let visible = readable_text(&sensors);
    assert!(visible.contains("Temperatura · Cámara 413 · sensor 2"));
    assert!(visible.contains("Sonda norte"));
    assert!(!visible.contains("sensor.camara_"));
}

fn proxied_app() -> Application {
    app::testing::configure()
        .with_env("APP_URL", "http://localhost")
        .with_env("TRUSTED_PROXIES", "192.168.1.2")
        .create()
}

#[laravel::test(app = proxied_app)]
async fn login_preserves_https_only_from_the_configured_proxy(app: Application) -> laravel::Result<()> {
    let user = operator(true).await?;
    app.post("/login")
        .with_ip([192, 168, 1, 2])
        .header("x-forwarded-proto", "https")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("https://localhost/")
        .assert_authenticated_as(&user);
    app.post("/login")
        .with_ip([192, 168, 1, 3])
        .header("x-forwarded-proto", "https")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("http://localhost/");
    Ok(())
}

#[laravel::test]
async fn workspace_requires_a_session_and_api_still_requires_a_bearer(app: Application) -> laravel::Result<()> {
    app.get("/").await.assert_redirect_to("/login");
    app.get("/workspace/lots").await.assert_redirect_to("/login");
    app.post("/workspace/plans")
        .form([("name", "Forbidden")])
        .await
        .assert_redirect_to("/login");
    let user = operator(true).await?;
    app.get("/api/plans").acting_as(&user).await.assert_unauthorized();
    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Home")
        .missing("user.password");
    app.get("/workspace/plans")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Resource");
    Ok(())
}

#[laravel::test]
async fn ui_operators_need_the_same_write_permission_as_api_clients(app: Application) -> laravel::Result<()> {
    let user = operator(false).await?;
    app.post("/workspace/plans")
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("code", "DENIED".into()),
            ("name", "No".into()),
            ("reason", "No permission".into()),
        ])
        .await
        .assert_forbidden();
    app.assert_database_missing("plans", json!({"code":"DENIED"})).await;
    app.get("/workspace/plans/new")
        .acting_as(&user)
        .header("accept", "text/html")
        .await
        .assert_forbidden()
        .assert_inertia()
        .component("Error")
        .equals("error.status", 403);
    app.get("/operations/post-plans")
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.get("/operations/post-plans/open")
        .acting_as(&user)
        .await
        .assert_forbidden();
    app.get("/operations")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("operations", |operations: Vec<serde_json::Value>| {
            operations.iter().all(|op| op["method"] == "get")
        });
    app.get("/workspace/plans")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<serde_json::Value>| {
            links.iter().all(|link| link["write"] != true)
        });
    Ok(())
}

#[laravel::test]
async fn workspace_exposes_only_actions_in_the_operators_write_domains(app: Application) -> laravel::Result<()> {
    use serde_json::Value;
    for domain in ["catalogue", "plans", "production"] {
        let mut user = operator(false).await?;
        update!(user {
            can_write_catalogue: domain == "catalogue",
            can_write_plans: domain == "plans",
            can_write_production: domain == "production"
        })
        .await?;
        app.get("/").acting_as(&user).await.assert_inertia().equals(
            "capabilities",
            json!({"catalogue":domain == "catalogue","plans":domain == "plans","production":domain == "production"}),
        );
        app.get("/operations")
            .acting_as(&user)
            .await
            .assert_inertia()
            .satisfies("operations", |operations: Vec<Value>| {
                [
                    ("post-sensors", "catalogue"),
                    ("post-plans", "plans"),
                    ("post-lots", "production"),
                ]
                .iter()
                .all(|(id, permission)| {
                    operations.iter().any(|op| op["href"] == format!("/operations/{id}")) == (*permission == domain)
                }) && operations.iter().all(|op| {
                    !(op["method"] == "post"
                        && matches!(
                            op["title"].as_str(),
                            Some("Corregir lote" | "Corregir o cancelar movimiento")
                        ))
                })
            });
        for (resource, permission) in [("sensors", "catalogue"), ("plans", "plans"), ("lots", "production")] {
            let response = app.get(format!("/workspace/{resource}/new")).acting_as(&user).await;
            if domain == permission {
                response.assert_ok();
            } else {
                response.assert_forbidden();
            }
        }
    }
    Ok(())
}

#[laravel::test]
async fn ui_plan_forms_use_api_validation_and_keep_revision_conflicts(app: Application) -> laravel::Result<()> {
    let user = operator(true).await?;
    let key = str::uuid().to_string();
    app.post("/workspace/plans")
        .acting_as(&user)
        .form([
            ("command_id", key.as_str()),
            ("code", "UI-PLAN"),
            ("name", "Plan local"),
            ("reason", "Alta de prueba"),
        ])
        .await
        .assert_redirect();
    let plan = db::query!("SELECT id FROM plans WHERE code='UI-PLAN'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/plans/{plan}/versions/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Form")
        .has("fields");
    app.post(format!("/workspace/plans/{plan}/versions"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "0".into()),
            ("title", "Primera versión".into()),
            ("reason", "Prueba de etapas".into()),
            ("steps[0][name]", "Etapa final".into()),
            ("steps[0][duration_days]", "".into()),
            ("steps[0][temperature_min]", "5".into()),
            ("steps[0][temperature_max]", "15".into()),
            ("steps[0][humidity_min]", "60".into()),
            ("steps[0][humidity_max]", "80".into()),
        ])
        .await
        .assert_redirect();
    app.assert_database_has("plan_versions", json!({"plan_id":plan,"revision":1}))
        .await;
    app.get(format!("/workspace/plans/{plan}/versions/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<serde_json::Value>| {
            let rows = &fields.iter().find(|f| f["name"] == "steps").unwrap()["rows"];
            rows.as_array().is_some_and(|rows| rows.len() == 1)
                && rows[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["name"] == "name" && f["value"] == "Etapa final")
        });
    app.post(format!("/workspace/plans/{plan}/versions"))
        .acting_as(&user)
        .header(
            "referer",
            format!("http://localhost/workspace/plans/{plan}/versions/new"),
        )
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "0".into()),
            ("title", "Obsoleta".into()),
            ("reason", "Conflicto".into()),
            ("steps[0][name]", "Final".into()),
            ("steps[0][duration_days]", "".into()),
            ("steps[0][temperature_min]", "5".into()),
            ("steps[0][temperature_max]", "15".into()),
            ("steps[0][humidity_min]", "60".into()),
            ("steps[0][humidity_max]", "80".into()),
        ])
        .await
        .assert_redirect_back_with_errors(&["conflict"]);
    app.assert_database_missing("plan_versions", json!({"title":"Obsoleta"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn sensor_forms_preserve_mapping_precision_and_accept_browser_query_values(
    app: Application,
) -> laravel::Result<()> {
    use serde_json::Value;
    let user = operator(true).await?;
    let installation = str::uuid();
    let source =
        db::query!("INSERT INTO sources(installation_key,name) VALUES ({installation},'Fuente UI') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap();
    let chamber = db::query!("SELECT id FROM chambers WHERE kind <> 'terminal' ORDER BY id LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/sources/{source}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Resource");
    app.post("/workspace/sensors").acting_as(&user).json(json!({"command_id":str::uuid(),"source_id":source.to_string(),"entity_key":"sensor.ui_temperature","metric":"temperature","name":"Sensor UI","reason":"Alta"})).header("accept","text/html").await.assert_redirect();
    let sensor = db::query!("SELECT id FROM sensors WHERE source_id={source}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/workspace/sensors/{sensor}/mappings")).acting_as(&user).json(json!({"command_id":str::uuid(),"expected_revision":"0","reason":"Asignar","intervals":[{"chamber_id":chamber.to_string(),"starts_at":"2026-01-01T10:00:00.123456","ends_at":null,"position":"1","certainty":"confirmed","evidence_note":"Comprobación"}]})).header("accept","text/html").await.assert_redirect();
    app.get(format!("/workspace/sensors/{sensor}/mappings/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            let rows = &fields.iter().find(|f| f["name"] == "intervals").unwrap()["rows"];
            rows[0]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["name"] == "starts_at" && f["kind"] == "text" && f["value"] == "2026-01-01T10:00:00.123456Z")
        });
    app.get(format!(
        "/workspace/sensors/{sensor}/coverage?from=2026-01-01T10%3A00&to=2026-01-02T10%3A00"
    ))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_inertia()
    .component("Resource");
    app.get(format!("/workspace/sensors/{sensor}/coverage"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Form")
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .filter(|f| f["kind"] == "datetime-local")
                .all(|f| f["value"].as_str().is_some_and(|v| v.len() == 19))
        });
    app.post(format!("/workspace/sensors/{sensor}/mappings"))
        .acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":"1","reason":"Retirar asignaciones"}))
        .header("accept", "text/html")
        .await
        .assert_redirect();
    app.assert_database_has("sensor_mapping_revisions", json!({"sensor_id":sensor,"revision":2}))
        .await;
    Ok(())
}

#[laravel::test]
async fn chamber_plan_ui_copies_displays_and_edits_the_owned_plan(app: Application) -> laravel::Result<()> {
    use app::actions::plans;
    use serde_json::Value;
    let user = operator(true).await?;
    let actor = user.actor_id.unwrap();
    let source = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "template".into(),
            name: "Template".into(),
            reason: "Initial".into(),
        },
    )
    .await?;
    plans::publish(source.id,actor,&plans::Publication { command_id:str::uuid(),expected_revision:0,title:"Version 1".into(),reason:"Initial".into(),steps:serde_json::from_value(json!([{"name":"Final","duration_days":null,"temperature_min":"10","temperature_max":"10","humidity_min":"70","humidity_max":"75"}]))? }).await?;
    let chamber =
        db::query!("SELECT id FROM chambers WHERE kind='chamber' AND archived_at IS NULL ORDER BY id LIMIT 1")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/workspace/chambers/{chamber}/plan"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("source_plan_id", source.id.to_string()),
            ("reason", "Initial copy".into()),
        ])
        .await
        .assert_redirect_to(format!("/workspace/chambers/{chamber}/plan"));
    let plan = db::query!("SELECT id FROM plans WHERE chamber_id={chamber}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/chambers/{chamber}/plan"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Resource")
        .equals("content.rows.0.cells.2.text", "10")
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .any(|link| link["href"] == format!("/workspace/plans/{plan}/edit"))
        });
    app.get(format!("/workspace/plans/{plan}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Form")
        .equals("submit_label", "Publicar y aplicar la versión 2")
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|f| f["name"] == "expected_edit_revision" && f["kind"] == "hidden" && f["value"] == 0)
                && fields.iter().find(|f| f["name"] == "steps").unwrap()["rows"]
                    .as_array()
                    .unwrap()
                    .len()
                    == 1
        });
    app.patch(format!("/workspace/plans/{plan}"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "1".into()),
            ("expected_edit_revision", "0".into()),
            ("title", "Corrected".into()),
            ("reason", "Correct limits".into()),
            ("steps[0][name]", "Final".into()),
            ("steps[0][duration_days]", "".into()),
            ("steps[0][temperature_min]", "11".into()),
            ("steps[0][temperature_max]", "11".into()),
            ("steps[0][humidity_min]", "70".into()),
            ("steps[0][humidity_max]", "75".into()),
        ])
        .await
        .assert_redirect_to(format!("/workspace/plans/{plan}"));
    app.get(format!("/workspace/plans/{plan}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Resource")
        .equals("content.rows.0.cells.2.text", "11");
    app.assert_database_has("plan_versions", json!({"plan_id":plan,"revision":2,"edit_revision":0}))
        .await;
    app.get(format!("/workspace/plans/{plan}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("submit_label", "Publicar y aplicar la versión 3")
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "expected_revision" && field["value"] == 2)
                && fields
                    .iter()
                    .any(|field| field["name"] == "expected_edit_revision" && field["value"] == 0)
                && fields
                    .iter()
                    .any(|field| field["name"] == "title" && field["value"] == "Corrected")
        });
    let reader = operator(false).await?;
    app.get(format!("/workspace/chambers/{chamber}/plan"))
        .acting_as(&reader)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            links.iter().all(|link| link["write"] != true)
        });
    Ok(())
}

fn capture_app() -> Application {
    app::testing::configure()
        .with_env("HA_INGEST_SOURCE_ID", "100000")
        .create()
}

#[laravel::test]
async fn workspace_creates_chambers_and_initial_plans_and_explains_version_changes(
    app: Application,
) -> laravel::Result<()> {
    use serde_json::Value;
    let user = operator(true).await?;
    app.post("/workspace/chambers")
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("code", "UI-ROOM".into()),
            ("name", "Cámara nueva".into()),
            ("kind", "chamber".into()),
            ("reason", "Alta".into()),
        ])
        .await
        .assert_redirect();
    let chamber = db::query!("SELECT id FROM chambers WHERE code='UI-ROOM'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/chambers/{chamber}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "expected_revision" && field["value"] == 1)
                && fields
                    .iter()
                    .any(|field| field["name"] == "name" && field["value"] == "Cámara nueva")
        });
    app.patch(format!("/workspace/chambers/{chamber}"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "1".into()),
            ("name", "Cámara corregida".into()),
            ("reason", "Corregir nombre".into()),
        ])
        .await
        .assert_redirect();
    app.assert_database_has("chambers", json!({"id":chamber,"name":"Cámara corregida"}))
        .await;
    app.get(format!("/workspace/chambers/{chamber}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .any(|link| link["href"] == format!("/workspace/chambers/{chamber}/archive/new"))
                && !links
                    .iter()
                    .any(|link| link["href"] == format!("/workspace/chambers/{chamber}/archive/restore"))
        });
    app.post(format!("/workspace/chambers/{chamber}/archive"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "2".into()),
            ("reason", "Retirar temporalmente".into()),
        ])
        .await
        .assert_redirect();
    app.get(format!("/workspace/chambers/{chamber}/archive/restore"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "expected_revision" && field["value"] == 3)
        });
    app.get(format!("/workspace/chambers/{chamber}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .any(|link| link["href"] == format!("/workspace/chambers/{chamber}/archive/restore"))
                && links
                    .iter()
                    .any(|link| link["href"] == format!("/workspace/chambers/{chamber}/edit"))
                && !links
                    .iter()
                    .any(|link| link["href"] == format!("/workspace/chambers/{chamber}/archive/new"))
        });
    app.delete(format!("/workspace/chambers/{chamber}/archive"))
        .acting_as(&user)
        .form([
            ("command_id", str::uuid().to_string()),
            ("expected_revision", "3".into()),
            ("reason", "Volver a usar".into()),
        ])
        .await
        .assert_redirect();
    app.assert_database_has(
        "chambers",
        json!({"id":chamber,"archived_at":null,"catalogue_revision":4}),
    )
    .await;
    app.get(format!("/workspace/chambers/{chamber}/plan/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            ["source_plan_id", "title", "steps"]
                .iter()
                .all(|name| fields.iter().any(|field| field["name"] == *name))
        });
    let steps = json!([{"name":"Final","duration_days":null,"temperature_min":"5","temperature_max":"15","humidity_min":"60","humidity_max":"80"}]);
    app.post(format!("/workspace/chambers/{chamber}/plan")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"source_plan_id":null,"title":"Plan inicial","steps":steps,"reason":"Crear desde cero"}))
        .header("accept", "text/html").await.assert_redirect();
    let plan = db::query!("SELECT id FROM plans WHERE chamber_id={chamber}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/plans/{plan}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("submit_label", "Publicar y aplicar la versión 2")
        .satisfies("fields", |fields: Vec<Value>| {
            fields.iter().any(|field| {
                field["name"] == "expected_editable" && field["kind"] == "hidden" && field["value"] == false
            })
        });
    let entry_on = app::actions::production_commands::today()?
        .checked_sub(15.days())?
        .to_string();
    app.post("/workspace/lots").acting_as(&user)
        .json(json!({"command_id":str::uuid(),"code":"UI-INITIAL-PLAN","occurred_on":entry_on,"quantity":"10","destination_id":chamber,"reason":"Entrada"}))
        .header("accept", "text/html").await.assert_redirect();
    app::actions::lot_intakes::sync_due().await?;
    app.get(format!("/workspace/plans/{plan}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("submit_label", "Publicar y aplicar la versión 2")
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "expected_editable" && field["value"] == false)
        })
        .satisfies("description", |description: String| {
            description.starts_with("Publicar y aplicar la versión 2.")
        });
    app.get(format!("/workspace/plans/{plan}/versions/1"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            !links
                .iter()
                .any(|link| link["href"] == format!("/workspace/plans/{plan}/versions/1/edit"))
        });
    app.get(format!("/workspace/plans/{plan}/versions/1/edit"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form")
        .equals("blocked", true)
        .equals("submit_label", "Guardar corrección en la versión 1")
        .satisfies("description", |description: String| {
            description.contains("ya no admite corrección directa")
        });
    for (path, blocked) in [
        (format!("/workspace/plans/{plan}"), false),
        (format!("/workspace/plans/{plan}/versions/1"), true),
    ] {
        let response = app.patch(&path).acting_as(&user).from(&format!("{path}/edit"))
            .json(json!({"command_id":str::uuid(),"expected_revision":"1","expected_edit_revision":"0","expected_editable":"true","title":"Borrador original","steps":steps,"reason":"Corrección abierta antes del primer uso"}))
            .header("accept", "text/html").await;
        response.assert_redirect_back_with_errors(&["conflict"]);
        app.get(format!("{path}/edit"))
            .acting_as(&user)
            .with_cookies_from(&response)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Form")
            .equals("blocked", blocked)
            .has("errors.conflict");
    }
    app.assert_database_count("plan_versions", 1).await;
    app.patch(format!("/workspace/plans/{plan}")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":"1","expected_edit_revision":"0","expected_editable":"false","title":"Nueva versión confirmada","steps":steps,"reason":"Publicar después de revisar"}))
        .header("accept", "text/html").await.assert_redirect();
    app.assert_database_has(
        "plan_versions",
        json!({"plan_id":plan,"revision":2,"title":"Nueva versión confirmada"}),
    )
    .await;
    Ok(())
}

#[laravel::test(app = capture_app)]
async fn capture_upload_keeps_original_bytes_and_checks_operator_permissions(app: Application) -> laravel::Result<()> {
    use laravel::http::client::Attachment;
    let user = operator(true).await?;
    let installation = str::uuid();
    db::query!("INSERT INTO sources(id,installation_key,name) VALUES (100000,{installation},'Fuente UI')")
        .insert()
        .await?;
    db::query!(
        "INSERT INTO source_epochs(source_id,epoch_key,identity_contract) VALUES (100000,'capture-ui','{{}}'::jsonb)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO sensors(source_id,entity_key,metric,name) VALUES (100000,'sensor.ui','temperature','Sensor UI')"
    )
    .insert()
    .await?;
    let raw = r#"{ "protocol_version":"1", "batch_key":"ui-upload", "epoch_key":"capture-ui", "lane":"live", "items":[{"entity_key":"sensor.ui","namespace":"ha-report-v1","event_key":"ui-report","state":"5.2","unit":"°C","timestamp":"2026-01-01T10:00:00.123456Z","attributes":{"note":"  conservar  "}}]}"#;
    for _ in 0..2 {
        app.post("/capture/batches")
            .acting_as(&user)
            .attach("file", Attachment::from_data(raw.as_bytes().to_vec(), "original.json"))
            .await
            .assert_redirect_to("/capture");
    }
    let bytes = db::query!("SELECT payload FROM ingestion_batches WHERE batch_key='ui-upload'")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(bytes, raw.as_bytes());
    app.assert_database_count("ingestion_batches", 1).await;
    let reader = operator(false).await?;
    app.post("/capture/batches")
        .acting_as(&reader)
        .attach("file", Attachment::from_data(raw.as_bytes().to_vec(), "original.json"))
        .await
        .assert_forbidden();
    app.post("/capture/batches")
        .acting_as(&user)
        .from("/capture")
        .attach("file", Attachment::fake("large.json", 1025))
        .await
        .assert_redirect_back_with_errors(&["file"]);
    Ok(())
}

#[laravel::test]
async fn every_resource_operation_has_an_accessible_form_or_selector(app: Application) -> laravel::Result<()> {
    let user = operator(true).await?;
    for op in app::http::workspace::operations::all() {
        app.get(format!("/operations/{}", op.id))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Form");
    }
    let operations = app::http::workspace::operations::all();
    for api in app.routes().iter().filter(|route| {
        route.uri.starts_with("/api/")
            && !route.uri.starts_with("/api/ingestion/")
            && !route.uri.starts_with("/api/home-assistant/")
            && route.uri != "/api/version"
            && !route.methods.contains(&"ANY".to_string())
    }) {
        for method in api.methods.iter().filter(|method| method.as_str() != "HEAD") {
            let path = api.uri.strip_prefix("/api").unwrap();
            assert!(
                operations
                    .iter()
                    .any(|op| op.path == path && op.method == method.to_lowercase()),
                "Sin formulario: {method} {path}"
            );
            assert!(
                app.routes().iter().any(|web| web.uri == format!("/workspace{path}")
                    && web.methods.contains(method)
                    && web.handler == api.handler),
                "La UI no comparte el handler de {method} {path}"
            );
        }
    }
    Ok(())
}

#[laravel::test]
async fn lot_intake_form_exposes_only_entry_date_and_active_destination_chambers(
    app: Application,
) -> laravel::Result<()> {
    use serde_json::Value;
    let user = operator(true).await?;
    let destinations = db::query!("SELECT id::text FROM chambers WHERE kind='chamber' AND archived_at IS NULL AND code <> 'villarroya-01-01-102' ORDER BY code,id")
        .select_as::<String>().await?;
    assert!(!destinations.is_empty());
    app.get("/workspace/lots/new")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form")
        .satisfies("description", |description: String| {
            description.contains("102")
                && description.contains("15 días naturales")
                && description.contains("Madrid")
                && description.contains("misma fecha")
        })
        .satisfies("fields", |fields: Vec<Value>| {
            let names: Vec<_> = fields.iter().filter_map(|field| field["name"].as_str()).collect();
            let options = fields.iter().find(|field| field["name"] == "destination_id").unwrap()["options"]
                .as_array()
                .unwrap()
                .iter()
                .map(|option| option["value"].as_str().unwrap())
                .collect::<Vec<_>>();
            names
                == [
                    "command_id",
                    "code",
                    "quantity",
                    "occurred_on",
                    "destination_id",
                    "reason",
                ]
                && options == destinations.iter().map(String::as_str).collect::<Vec<_>>()
        });
    Ok(())
}

#[laravel::test]
async fn workspace_intake_correction_keeps_derived_dates_and_managed_actions_read_only(
    app: Application,
) -> laravel::Result<()> {
    use laravel::time::Timestamp;
    use serde_json::Value;
    app.travel_to("2026-10-20T12:00:00Z".parse::<Timestamp>()?);
    let user = operator(true).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post("/workspace/lots").acting_as(&user)
        .json(json!({"command_id":str::uuid(),"code":"UI-INTAKE","quantity":"12","occurred_on":"2026-10-15","destination_id":destination,"reason":"Entrada de prueba"}))
        .header("accept", "text/html").await.assert_redirect();
    let lot = db::query!("SELECT id FROM lots WHERE code='UI-INTAKE'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let portion = db::query!("SELECT id FROM lot_portions WHERE lot_id={lot}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/lots/{lot}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            let content = content.to_string();
            content.contains("15/10/2026") && content.contains("30/10/2026") && content.contains("Pendiente")
        })
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .any(|link| link["href"] == format!("/workspace/lots/{lot}/intake/edit"))
        });
    app.get(format!("/workspace/lots/{lot}/intake/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Form")
        .satisfies("description", |description: String| {
            description.contains("30/10/2026") && description.contains("calculada")
        })
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "received_on" && field["value"] == "2026-10-15")
                && fields
                    .iter()
                    .any(|field| field["name"] == "destination_id" && field["value"] == destination)
                && fields.iter().any(|field| {
                    field["name"] == "expected_revision" && field["kind"] == "hidden" && field["value"] == 0
                })
                && fields.iter().any(|field| {
                    field["name"] == "expected_route_revision" && field["kind"] == "hidden" && field["value"] == 1
                })
                && fields.iter().all(|field| {
                    !matches!(
                        field["name"].as_str(),
                        Some("due_on" | "exit_on" | "destination_entered_on" | "quantity")
                    )
                })
        });
    app.get(format!("/workspace/lots/{lot}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields.iter().all(|field| field["name"] != "created_on")
        });
    app.get(format!("/workspace/lots/{lot}/portions"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            !content
                .to_string()
                .contains(&format!("/lot-portions/{portion}/movements/new"))
        });
    app.get(format!("/workspace/lot-portions/{portion}/movements/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("blocked", true);
    app.patch(format!("/workspace/lots/{lot}/intake")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":"0","expected_route_revision":"1","received_on":"2026-10-16","destination_id":destination.to_string(),"reason":"Corregir entrada"}))
        .header("accept", "text/html").await.assert_redirect_to(format!("/workspace/lots/{lot}"));
    app.get(format!("/workspace/lots/{lot}/intake/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("description", |description: String| description.contains("31/10/2026"))
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "received_on" && field["value"] == "2026-10-16")
                && fields
                    .iter()
                    .any(|field| field["name"] == "expected_revision" && field["value"] == 1)
        });
    app.patch(format!("/workspace/lots/{lot}/intake")).acting_as(&user)
        .from(&format!("/workspace/lots/{lot}/intake/edit"))
        .json(json!({"command_id":str::uuid(),"expected_revision":"0","expected_route_revision":"1","received_on":"2026-10-17","reason":"Borrador antiguo"}))
        .header("accept", "text/html").await.assert_redirect_back_with_errors(&["conflict"]);
    for suffix in ["/intake", "/intake/revisions", "/intake/revisions/1"] {
        app.get(format!("/workspace/lots/{lot}{suffix}"))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Resource");
    }
    Ok(())
}

#[laravel::test]
async fn workspace_exposes_later_moves_but_keeps_the_initial_transfer_managed(app: Application) -> laravel::Result<()> {
    use laravel::time::Timestamp;
    use serde_json::Value;
    app.travel_to("2026-11-01T12:00:00Z".parse::<Timestamp>()?);
    let user = operator(true).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post("/workspace/lots").acting_as(&user)
        .json(json!({"command_id":str::uuid(),"code":"UI-TRANSFERRED","quantity":"12","occurred_on":"2026-10-15","destination_id":destination,"reason":"Entrada de prueba"}))
        .header("accept", "text/html").await.assert_redirect();
    let lot = db::query!("SELECT id FROM lots WHERE code='UI-TRANSFERRED'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app::actions::lot_intakes::sync_due().await?;
    let movement = db::query!("SELECT command_id FROM lot_intake_transfers WHERE lot_id={lot}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let current_portion = db::query!("SELECT id FROM lot_portions p WHERE lot_id={lot} AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)")
        .scalar::<i64>().await?.unwrap();
    app.get(format!("/workspace/lots/{lot}/portions"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            content
                .to_string()
                .contains(&format!("/lot-portions/{current_portion}/movements/new"))
        });
    app.get(format!("/workspace/lot-portions/{current_portion}/movements/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("blocked", false);
    app.get(format!("/workspace/movements/{movement}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .all(|link| link["href"] != format!("/workspace/movements/{movement}/edit"))
        });
    app.get(format!("/workspace/movements/{movement}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("blocked", true);
    Ok(())
}

#[laravel::test]
async fn workspace_keeps_legacy_lot_corrections_and_manual_moves_available(app: Application) -> laravel::Result<()> {
    use app::actions::production::{self, Reception};
    use serde_json::Value;
    let user = operator(true).await?;
    let today = app::actions::production_commands::today()?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let receipt = production::receive(
        user.actor_id.unwrap(),
        &Reception {
            command_id: str::uuid(),
            code: "UI-LEGACY".into(),
            created_on: today,
            unit: "pieces".into(),
            quantity: "5".into(),
            chamber_id: chamber,
            occurred_on: today,
            reason: "Registro histórico de prueba".into(),
        },
    )
    .await?;
    let lot = receipt["lot_id"].as_i64().unwrap();
    let portion = receipt["portion_id"].as_i64().unwrap();
    app.get(format!("/workspace/lots/{lot}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields.iter().any(|field| field["name"] == "created_on")
        });
    app.get(format!("/workspace/lots/{lot}/portions"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            content
                .to_string()
                .contains(&format!("/lot-portions/{portion}/movements/new"))
        });
    app.get(format!("/workspace/lot-portions/{portion}/movements/new"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("blocked", false);
    app.get(format!("/workspace/lots/{lot}"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .all(|link| link["href"] != format!("/workspace/lots/{lot}/intake/edit"))
        });
    Ok(())
}

#[laravel::test]
async fn form_controls_match_api_types_and_the_server_rejects_bypassed_constraints(
    app: Application,
) -> laravel::Result<()> {
    use serde_json::Value;
    let user = operator(true).await?;
    app.get("/workspace/lots/new")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            let quantity = fields.iter().find(|f| f["name"] == "quantity").unwrap();
            let date = fields.iter().find(|f| f["name"] == "occurred_on").unwrap();
            quantity["kind"] == "decimal"
                && quantity["constraints"]["step"] == "1"
                && quantity["constraints"]["min"] == "1"
                && date["constraints"]["max"].is_string()
        });
    app.get("/workspace/sensors/new")
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            let metric = fields.iter().find(|f| f["name"] == "metric").unwrap();
            let entity = fields.iter().find(|f| f["name"] == "entity_key").unwrap();
            metric["kind"] == "select"
                && metric["options"].as_array().unwrap().len() == 2
                && entity["constraints"]["max_length"] == 255
                && entity["constraints"]["min_length"] == 8
        });
    let chamber = db::query!("SELECT id FROM chambers WHERE kind='chamber' AND code <> 'villarroya-01-01-102' AND archived_at IS NULL ORDER BY id LIMIT 1")
        .scalar::<i64>()
        .await?
        .unwrap();
    let today = app::actions::production_commands::today()?.to_string();
    for quantity in ["1.5", "-1", "0", "letras"] {
        app.post("/workspace/lots")
            .acting_as(&user)
            .from("/workspace/lots/new")
            .form([
                ("command_id", str::uuid().to_string()),
                ("code", "INVALID".into()),
                ("occurred_on", today.clone()),
                ("destination_id", chamber.to_string()),
                ("quantity", quantity.into()),
                ("reason", "Prueba de validación".into()),
            ])
            .await
            .assert_redirect_back_with_errors(&["quantity"]);
    }
    app.assert_database_missing("lots", json!({"code":"INVALID"})).await;
    app.post("/workspace/plans")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .form([("name", "Intento externo")])
        .await
        .assert_status(419);
    Ok(())
}

#[laravel::test]
async fn password_login_logout_and_unlinked_accounts_are_protected(app: Application) -> laravel::Result<()> {
    let user = operator(true).await?;
    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_guest();
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_redirect_to("/").assert_authenticated_as(&user);
    app.get("/workspace/lots")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Resource");
    let logout = app.post("/logout").with_cookies_from(&login).await;
    logout.assert_redirect_to("/login").assert_guest();
    app.get("/workspace/lots")
        .with_cookies_from(&logout)
        .await
        .assert_redirect_to("/login");
    let unlinked = User::factory().create().await?;
    app.get("/").acting_as(&unlinked).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn ui_json_forms_cover_the_production_and_incident_workflow(app: Application) -> laravel::Result<()> {
    use app::actions::{chamber_plans, plans};
    use serde_json::Value;
    let user = operator(true).await?;
    let actor = user.actor_id.unwrap();
    let today = app::actions::production_commands::today()?.to_string();
    let entry_on = app::actions::production_commands::today()?
        .checked_sub(15.days())?
        .to_string();
    let chambers = db::query!("SELECT id FROM chambers WHERE kind='chamber' AND code <> 'villarroya-01-01-102' AND archived_at IS NULL ORDER BY id LIMIT 2")
        .select_as::<i64>()
        .await?;
    let plan = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "FLOW".into(),
            name: "Prueba UI".into(),
            reason: "Prueba".into(),
        },
    )
    .await?;
    let version = plans::publish(plan.id,actor,&plans::Publication { command_id:str::uuid(),expected_revision:0,title:"Final".into(),reason:"Prueba".into(),steps:serde_json::from_value(json!([{"name":"Final","duration_days":null,"temperature_min":"5","temperature_max":"15","humidity_min":"60","humidity_max":"80"}]))? }).await?;
    for chamber in &chambers {
        chamber_plans::publish(
            *chamber,
            actor,
            &chamber_plans::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Prueba".into(),
                intervals: vec![chamber_plans::Interval {
                    plan_version_id: version,
                    starts_on: today.parse()?,
                    ends_on: None,
                }],
            },
        )
        .await?;
    }
    let key = str::uuid();
    let payload = json!({"command_id":key,"code":"UI-LOT","quantity":"12","destination_id":chambers[0].to_string(),"occurred_on":entry_on,"reason":"Entrada local"});
    for _ in 0..2 {
        app.post("/workspace/lots")
            .acting_as(&user)
            .json(payload.clone())
            .header("accept", "text/html")
            .await
            .assert_redirect();
    }
    app::actions::lot_intakes::sync_due().await?;
    let lot = db::query!("SELECT id FROM lots WHERE code='UI-LOT'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.assert_database_count("lots", 1).await;
    let portion = db::query!("SELECT id FROM lot_portions p WHERE lot_id={lot} AND NOT EXISTS(SELECT 1 FROM portion_consumptions x WHERE x.portion_id=p.id)")
        .scalar::<i64>()
        .await?
        .unwrap();
    let state = app::actions::chamber_control::current(chambers[0]).await?;
    app.post(format!("/workspace/chambers/{}/manual-setpoints",chambers[0])).acting_as(&user).json(json!({"command_id":str::uuid(),"expected_revision":state["revision"].to_string(),"reason":"Ajuste","limits":{"temperature_min":"6","temperature_max":"14","humidity_min":"65","humidity_max":"75"}})).header("accept","text/html").await.assert_redirect();
    let state = app::actions::chamber_control::current(chambers[0]).await?;
    let chamber = chambers[0];
    let manual = db::query!("SELECT active_manual_id FROM chamber_controls WHERE chamber_id={chamber}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!(
        "/workspace/chambers/{}/manual-setpoint-withdrawals/new",
        chambers[0]
    ))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_inertia()
    .component("Form");
    app.post(format!("/workspace/chambers/{}/manual-setpoint-withdrawals",chambers[0])).acting_as(&user).json(json!({"command_id":str::uuid(),"expected_revision":state["revision"].to_string(),"manual_id":manual.to_string(),"reason":"Volver al plan"})).header("accept","text/html").await.assert_redirect();
    app.assert_database_has(
        "manual_setpoint_endings",
        json!({"manual_id":manual,"cause":"withdrawn"}),
    )
    .await;
    app.post(format!("/workspace/lot-portions/{portion}/movements")).acting_as(&user).json(json!({"command_id":str::uuid(),"quantity":"4","destination_id":chambers[1].to_string(),"occurred_on":today,"next_reference_lot_id":null,"reason":"Traslado parcial"})).header("accept","text/html").await.assert_redirect();
    let movement =
        db::query!("SELECT movement_id FROM effective_movements WHERE lot_id={lot} ORDER BY movement_id DESC LIMIT 1")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.get(format!("/workspace/movements/{movement}/revisions/new"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form");
    app.get(format!("/workspace/lots/{lot}/revisions/new"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form");
    app.post("/workspace/incidents").acting_as(&user).json(json!({"_command_id":str::uuid(),"lot_id":lot.to_string(),"title":"Observación","description":"Prueba de incidencia","occurred_on":today})).header("accept","text/html").await.assert_redirect();
    let incident = db::query!("SELECT id FROM incidents WHERE origin='manual'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/workspace/incidents/{incident}/management/edit"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form");
    app.patch(format!("/workspace/incidents/{incident}/management")).acting_as(&user).json(json!({"_command_id":str::uuid(),"_revision":"1","status":"following","responsible_actor_id":actor.to_string()})).header("accept","text/html").await.assert_redirect();
    app.assert_database_has(
        "incident_revisions",
        json!({"incident_id":incident,"revision":2,"status":"following","responsible_actor_id":actor}),
    )
    .await;
    app.post(format!("/workspace/incidents/{incident}/actions"))
        .acting_as(&user)
        .json(json!({"_command_id":str::uuid(),"description":"Comprobación"}))
        .header("accept", "text/html")
        .await
        .assert_redirect();
    let action = db::query!("SELECT action_id::text FROM incident_action_revisions WHERE incident_id={incident}")
        .scalar::<String>()
        .await?
        .unwrap();
    app.get(format!("/workspace/incidents/{incident}/actions/{action}/edit"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Form")
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "_revision" && field["value"] == 1)
                && fields
                    .iter()
                    .any(|field| field["name"] == "description" && field["value"] == "Comprobación")
        });
    app.patch(format!("/workspace/incidents/{incident}/actions/{action}"))
        .acting_as(&user)
        .json(json!({"_command_id":str::uuid(),"_revision":"1","description":"Comprobación corregida"}))
        .header("accept", "text/html")
        .await
        .assert_redirect();
    let actions = db::query!(
        "SELECT jsonb_agg(description ORDER BY revision) FROM incident_action_revisions WHERE incident_id={incident}"
    )
    .scalar::<Value>()
    .await?
    .unwrap();
    assert_eq!(actions, json!(["Comprobación", "Comprobación corregida"]));
    app.get(format!("/workspace/incidents/{incident}/actions"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            let rows = &content["rows"];
            rows.as_array().unwrap().len() == 1 && content.to_string().contains("Comprobación corregida")
        })
        .satisfies("links", |links: Vec<Value>| {
            links
                .iter()
                .any(|link| link["href"] == format!("/workspace/incidents/{incident}/actions?view=history"))
        });
    app.get(format!("/workspace/incidents/{incident}/actions?view=history"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            content["rows"].as_array().unwrap().len() == 2
        });
    app.get(format!("/workspace/incidents/{incident}/actions/{action}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "_revision" && field["value"] == 2)
                && fields
                    .iter()
                    .any(|field| field["name"] == "description" && field["value"] == "Comprobación corregida")
        });
    let reader = operator(false).await?;
    app.get(format!("/workspace/incidents/{incident}/actions"))
        .acting_as(&reader)
        .await
        .assert_inertia()
        .satisfies("content", |content: Value| {
            !content.to_string().contains(&format!("/actions/{action}/edit"))
        });
    let route_revision = app::actions::movement_replay::route_revision(lot).await?;
    app.patch(format!("/workspace/lots/{lot}")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":"0","expected_route_revision":route_revision.to_string(),"code":"UI-LOT-CORRECTED","reason":"Corregir código"}))
        .header("accept", "text/html").await.assert_redirect();
    app.get(format!("/workspace/lots/{lot}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "code" && field["value"] == "UI-LOT-CORRECTED")
                && fields
                    .iter()
                    .any(|field| field["name"] == "expected_revision" && field["value"] == 1)
        });
    let route_revision = app::actions::movement_replay::route_revision(lot).await?;
    app.patch(format!("/workspace/movements/{movement}")).acting_as(&user)
        .json(json!({"command_id":str::uuid(),"expected_revision":"0","expected_route_revision":route_revision.to_string(),"quantity":"5","reason":"Corregir piezas"}))
        .header("accept", "text/html").await.assert_redirect();
    app.get(format!("/workspace/movements/{movement}/edit"))
        .acting_as(&user)
        .await
        .assert_inertia()
        .satisfies("fields", |fields: Vec<Value>| {
            fields
                .iter()
                .any(|field| field["name"] == "quantity" && field["value"] == "5")
                && fields
                    .iter()
                    .any(|field| field["name"] == "expected_revision" && field["value"] == 1)
        });
    for suffix in ["", "/portions", "/trace", "/route", "/revisions", "/incidents"] {
        app.get(format!("/workspace/lots/{lot}{suffix}"))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Resource");
    }
    Ok(())
}
