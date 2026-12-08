use app::actions::{api_tokens, production};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

struct Setup {
    actor: i64,
    token: String,
    lot: i64,
}

async fn setup(app: &Application) -> laravel::Result<Setup> {
    app.travel_to("2026-12-08T23:30:00Z".parse::<Timestamp>()?);
    app.freeze_time();
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Operador de incidencias') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Incidencias", false, false, true, 30).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let received = production::receive(
        actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "L-INC".into(),
            created_on: "2026-11-20".parse()?,
            unit: "pieces".into(),
            quantity: "10".into(),
            chamber_id: chamber,
            occurred_on: "2026-12-08".parse()?,
            reason: "Entrada".into(),
        },
    )
    .await?;
    Ok(Setup {
        actor,
        token,
        lot: received["lot_id"].as_i64().unwrap(),
    })
}

fn note() -> Value {
    json!({"title":"Revisión del lote","description":"Se observa una diferencia de color."})
}

async fn create(app: &Application, s: &Setup) -> Value {
    let response = app
        .post(format!("/api/lots/{}/incidents", s.lot))
        .token(&s.token)
        .json(note())
        .await;
    response.assert_ok();
    response.json()["data"].clone()
}

#[laravel::test]
async fn a_manual_incident_needs_only_title_and_description_and_defaults_to_madrid_today(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    assert_eq!(incident["occurred_on"], "2026-12-09");
    assert_eq!(incident["category"], "observation");
    assert_eq!(incident["origin"], "manual");
    assert_eq!(incident["actor_id"], s.actor);
    assert_eq!(incident["status"], "open");
    assert_eq!(incident["fact_status"], "recorded");
    assert_eq!(incident["lots"][0]["id"], s.lot);
    app.assert_database_count("incident_revisions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn optional_idempotency_keys_replay_original_receipts_even_across_midnight(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let path = format!("/api/lots/{}/incidents", s.lot);
    let key = str::uuid().to_string();
    let first = app
        .post(&path)
        .token(&s.token)
        .header("Idempotency-Key", &key)
        .json(note())
        .await;
    first.assert_ok();
    app.travel_to("2026-12-10T01:00:00Z".parse::<Timestamp>()?);
    app.post(&path)
        .token(&s.token)
        .header("Idempotency-Key", &key)
        .json(note())
        .await
        .assert_ok()
        .assert_exact_json(first.json());
    app.post(&path)
        .token(&s.token)
        .header("Idempotency-Key", &key)
        .json(json!({"title":"Otro","description":"Otro contenido"}))
        .await
        .assert_status(409);
    app.assert_database_count("incidents", 1).await;
    app.post(&path).token(&s.token).json(note()).await.assert_ok();
    app.assert_database_count("incidents", 2).await;
    Ok(())
}

#[laravel::test]
async fn edits_keep_previous_text_dates_and_actor_and_can_detect_stale_forms(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}", incident["id"]);
    let corrected = json!({"title":"Título corregido","description":"Detalle corregido","occurred_on":"2026-12-07"});
    app.patch(&path)
        .token(&s.token)
        .header("If-Match", "1")
        .json(corrected.clone())
        .await
        .assert_ok()
        .assert_json_path("data.revision", 2)
        .assert_json_path("data.occurred_on", "2026-12-07");
    app.patch(&path)
        .token(&s.token)
        .header("If-Match", "1")
        .json(corrected)
        .await
        .assert_status(409);
    app.get(format!("{path}/revisions?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("next_before", 2);
    app.get(format!("{path}/revisions?before=2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.title", "Revisión del lote")
        .assert_json_path("data.0.occurred_on", "2026-12-09")
        .assert_json_path("data.0.actor_id", s.actor);
    let immutable: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE incident_revisions SET description = 'rewrite'")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(immutable.is_err());
    let extend: laravel::Result<()> = db::transaction(async |_| {
        let revision = incident["revision_id"].as_i64().unwrap();
        db::query!("INSERT INTO incident_lots(revision_id,lot_id) VALUES ({revision},{s.lot})")
            .insert()
            .await?;
        Ok(())
    })
    .await;
    assert!(extend.is_err());
    Ok(())
}

#[laravel::test]
async fn followup_actions_and_management_preserve_the_incident_and_their_own_history(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}", incident["id"]);
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"status":"following","responsible_actor_id":s.actor}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "following")
        .assert_json_path("data.fact_status", "recorded");
    let action = app
        .post(format!("{path}/actions"))
        .token(&s.token)
        .json(json!({"description":"Se revisó el lote."}))
        .await;
    action.assert_ok();
    let action_id = action.json()["action_id"].as_str().unwrap().to_string();
    app.patch(format!("{path}/actions/{action_id}"))
        .token(&s.token)
        .header("If-Match", "1")
        .json(json!({"description":"Se revisó una porción del lote."}))
        .await
        .assert_ok()
        .assert_json_path("revision", 2);
    app.get(format!("{path}/actions"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.1.description", "Se revisó el lote.");
    let other = create(&app, &s).await;
    app.patch(format!("/api/incidents/{}/actions/{action_id}", other["id"]))
        .token(&s.token)
        .json(json!({"description":"Cross incident"}))
        .await
        .assert_status(404);
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"status":"closed"}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "closed")
        .assert_json_path("data.responsible_actor_id", s.actor);
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"status":"closed","responsible_actor_id":null}))
        .await
        .assert_ok()
        .assert_json_path("data.responsible_actor_id", Value::Null);
    app.assert_database_count("incidents", 2).await;
    Ok(())
}

#[laravel::test]
async fn incident_api_enforces_permissions_validates_simple_fields_and_rejects_spoofing(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let path = format!("/api/lots/{}/incidents", s.lot);
    let (_, read) = api_tokens::issue(s.actor, "Solo lectura", false, false, false, 30).await?;
    app.post(&path).json(note()).await.assert_status(401);
    app.post(&path).token(&read).json(note()).await.assert_status(403);
    for extra in [
        json!({"actor_id":s.actor}),
        json!({"category":"manual_setpoint"}),
        json!({"status":"closed"}),
        json!({"reason":"extra"}),
    ] {
        let mut body = note();
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        app.post(&path).token(&s.token).json(body).await.assert_status(422);
    }
    app.post(&path)
        .token(&s.token)
        .json(json!({"title":"","description":"Texto"}))
        .await
        .assert_status(422);
    let mut future = note();
    future["occurred_on"] = json!("2027-01-01");
    app.post(&path).token(&s.token).json(future).await.assert_status(422);
    let mut global = note();
    global["lot_id"] = json!(s.lot);
    let created = app.post("/api/incidents").token(&s.token).json(global).await;
    created.assert_ok();
    app.get("/api/incidents")
        .token(&read)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get(&path)
        .token(&read)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get("/api/incidents")
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    app.get("/api/incidents/9223372036854775807")
        .token(&s.token)
        .await
        .assert_status(404);
    app.assert_database_count("incidents", 1).await;
    Ok(())
}
