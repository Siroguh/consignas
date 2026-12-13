#[path = "support/stock.rs"]
mod stock;
use app::actions::{api_tokens, production_commands};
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
    let received = stock::place(
        actor,
        chamber,
        "L-INC",
        "10",
        "2026-11-20".parse()?,
        "2026-12-08".parse()?,
    )
    .await?;
    Ok(Setup {
        actor,
        token,
        lot: received["lot_id"].as_i64().unwrap(),
    })
}

fn note(lot: i64) -> Value {
    json!({"lot_id":lot,"command_id":str::uuid(),"title":"Revisión del lote","description":"Se observa una diferencia de color."})
}

async fn create(app: &Application, s: &Setup) -> Value {
    let response = app.post("/api/incidents").token(&s.token).json(note(s.lot)).await;
    response.assert_ok();
    response.json()["data"].clone()
}

#[laravel::test]
async fn deleting_an_incident_removes_it_from_management_and_preserves_evidence(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}", incident["id"]);
    let (_, reader) = api_tokens::issue(s.actor, "reader", false, false, false, 1).await?;
    let mut body = json!({"command_id":str::uuid(),"expected_revision":2,"reason":"Duplicada"});
    app.delete(&path)
        .token(&reader)
        .json(body.clone())
        .await
        .assert_status(403);
    app.delete(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["expected_revision"] = json!(1);
    let deleted = app.delete(&path).token(&s.token).json(body.clone()).await;
    deleted.assert_ok().assert_json_path("deleted", true);
    app.delete(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_exact_json(deleted.json());
    app.get(&path).token(&s.token).await.assert_status(404);
    app.get(format!("/api/incidents?lot_id={}", s.lot))
        .token(&s.token)
        .await
        .assert_json_count_at("data", 0);
    app.post(format!("{path}/actions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Late"}))
        .await
        .assert_status(404);
    app.assert_database_count("incident_revisions", 1).await;
    app.assert_database_count("incident_deletions", 1).await;
    Ok(())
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
    assert!(incident.get("actor_id").is_none());
    assert!(incident.get("updated_by").is_none());
    assert_eq!(incident["status"], "open");
    assert_eq!(incident["fact_status"], "recorded");
    assert_eq!(incident["lots"][0]["id"], s.lot);
    app.assert_database_count("incident_revisions", 1).await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn command_ids_replay_original_receipts_even_across_midnight(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let path = "/api/incidents".to_owned();
    let original = note(s.lot);
    let first = app.post(&path).token(&s.token).json(original.clone()).await;
    first.assert_ok();
    app.travel_to("2026-12-10T01:00:00Z".parse::<Timestamp>()?);
    app.post(&path)
        .token(&s.token)
        .json(original.clone())
        .await
        .assert_ok()
        .assert_exact_json(first.json());
    app.post(&path)
        .token(&s.token)
        .json(json!({"command_id":original["command_id"],"lot_id":s.lot,"title":"Otro","description":"Otro contenido"}))
        .await
        .assert_status(409);
    app.assert_database_count("incidents", 1).await;
    app.post(&path).token(&s.token).json(note(s.lot)).await.assert_ok();
    app.assert_database_count("incidents", 2).await;
    Ok(())
}

#[laravel::test]
async fn replay_redacts_old_receipts_without_rewriting_history(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let id = incident["id"].as_i64().unwrap();
    let key = str::uuid();
    let payload = json!({"actor_id":s.actor,"operation":"incident_status","incident_id":id,"status":"open",
        "expected_revision":1,"change_responsible":false,"responsible_actor_id":null});
    let command = production_commands::begin(
        key,
        s.actor,
        "incident",
        production_commands::today()?,
        "Apertura",
        &payload,
    )
    .await?;
    let receipt = json!({"data":{"id":id,"actor_id":s.actor,"updated_by":s.actor,"responsible_actor_id":null,
        "status":"open","details":[{"actor_name":"Operador","reason":"Apertura"}]}});
    production_commands::seal(command, receipt.clone()).await?;

    let path = format!("/api/incidents/{id}/management");
    app.patch(&path)
        .token(&s.token)
        .json(json!({"command_id":key,"expected_revision":1,"status":"open"}))
        .await
        .assert_ok()
        .assert_exact_json(json!({"data":{"id":id,"status":"open","details":[{"reason":"Apertura"}]}}));
    app.patch(&path)
        .token(&s.token)
        .json(json!({"command_id":key,"expected_revision":1,"status":"closed"}))
        .await
        .assert_status(409);
    assert_eq!(
        db::query!("SELECT receipt FROM production_commands WHERE id={command}")
            .scalar::<Value>()
            .await?,
        Some(receipt)
    );
    Ok(())
}

#[laravel::test]
async fn edits_keep_previous_text_and_dates_and_can_detect_stale_forms(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}", incident["id"]);
    let mut corrected = json!({"command_id":str::uuid(),"expected_revision":1,"title":"Título corregido","description":"Detalle corregido","occurred_on":"2026-12-07"});
    app.patch(&path)
        .token(&s.token)
        .json(corrected.clone())
        .await
        .assert_ok()
        .assert_json_path("data.revision", 2)
        .assert_json_path("data.occurred_on", "2026-12-07");
    corrected["command_id"] = json!(str::uuid());
    app.patch(&path)
        .token(&s.token)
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
        .assert_json_missing_path("data.0.actor_id");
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
        .json(
            json!({"command_id":str::uuid(),"expected_revision":1,"status":"following","responsible_actor_id":s.actor}),
        )
        .await
        .assert_unprocessable();
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"status":"following"}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "following")
        .assert_json_path("data.fact_status", "recorded");
    let action = app
        .post(format!("{path}/actions"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Se revisó el lote."}))
        .await;
    action.assert_ok();
    let action_id = action.json()["action_id"].as_str().unwrap().to_string();
    app.patch(format!("{path}/actions/{action_id}"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"description":"Se revisó una porción del lote."}))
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
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"description":"Cross incident"}))
        .await
        .assert_status(404);
    app.patch(format!("{path}/management"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":2,"status":"closed"}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "closed");
    let revisions = app.get(format!("{path}/revisions")).token(&s.token).await;
    revisions
        .assert_ok()
        .assert_json_missing_path("data.0.actor_id")
        .assert_json_missing_path("data.0.actor_name");
    assert!(revisions.json()["data"][0].get("responsible_actor_id").is_none());
    app.assert_database_count("incidents", 2).await;
    Ok(())
}

#[laravel::test]
async fn incident_api_enforces_permissions_validates_simple_fields_and_rejects_spoofing(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let path = "/api/incidents".to_owned();
    let (_, read) = api_tokens::issue(s.actor, "Solo lectura", false, false, false, 30).await?;
    app.post(&path).json(note(s.lot)).await.assert_status(401);
    app.post(&path).token(&read).json(note(s.lot)).await.assert_status(403);
    for extra in [
        json!({"actor_id":s.actor}),
        json!({"category":"manual_setpoint"}),
        json!({"command_id":str::uuid(),"expected_revision":2,"status":"closed"}),
        json!({"reason":"extra"}),
    ] {
        let mut body = note(s.lot);
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        app.post(&path).token(&s.token).json(body).await.assert_status(422);
    }
    app.post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"lot_id":s.lot,"title":"","description":"Texto"}))
        .await
        .assert_status(422);
    let mut future = note(s.lot);
    future["occurred_on"] = json!("2027-01-01");
    app.post(&path).token(&s.token).json(future).await.assert_status(422);
    let global = note(s.lot);
    let created = app.post("/api/incidents").token(&s.token).json(global).await;
    created.assert_ok();
    app.get("/api/incidents")
        .token(&read)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    app.get(format!("{path}?lot_id={}", s.lot))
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

#[laravel::test]
async fn current_actions_paginate_latest_revisions_without_resurrecting_old_text(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}/actions", incident["id"]);
    let first = app
        .post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Primera original"}))
        .await;
    first.assert_ok();
    let first_id = first.json()["action_id"].as_str().unwrap().to_string();
    let second = app
        .post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Segunda original"}))
        .await;
    second.assert_ok();
    let second_id = second.json()["action_id"].as_str().unwrap().to_string();
    for (revision, description) in [(1, "Primera corregida"), (2, "Primera definitiva")] {
        app.patch(format!("{path}/{first_id}"))
            .token(&s.token)
            .json(json!({"command_id":str::uuid(),"expected_revision":revision,"description":description}))
            .await
            .assert_ok();
    }
    app.post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Tercera"}))
        .await
        .assert_ok();
    app.patch(format!("{path}/{second_id}"))
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"description":"Segunda definitiva"}))
        .await
        .assert_ok();

    let page = app.get(format!("{path}?view=current&limit=2")).token(&s.token).await;
    page.assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.description", "Segunda definitiva")
        .assert_json_path("data.1.description", "Tercera");
    let cursor = page.json()["next_before"].as_i64().unwrap();
    let last = app
        .get(format!("{path}?view=current&limit=2&before={cursor}"))
        .token(&s.token)
        .await;
    last.assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.action_id", first_id.clone())
        .assert_json_path("data.0.description", "Primera definitiva")
        .assert_json_path("data.0.revision", 3)
        .assert_json_path("next_before", Value::Null);
    let last_id = last.json()["data"][0]["id"].as_i64().unwrap();
    app.get(format!("{path}?view=current&before={last_id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    let history = app
        .get(format!("{path}?action_id={first_id}&limit=1"))
        .token(&s.token)
        .await;
    history
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.revision", 3);
    let cursor = history.json()["next_before"].as_i64().unwrap();
    let older = app
        .get(format!("{path}?view=history&action_id={first_id}&before={cursor}"))
        .token(&s.token)
        .await;
    older
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.description", "Primera corregida")
        .assert_json_path("data.1.description", "Primera original")
        .assert_json_missing_path("data.1.actor_id")
        .assert_json_path("next_before", Value::Null);
    assert_eq!(history.json()["data"][0]["previous_id"], older.json()["data"][0]["id"]);
    assert_ne!(
        history.json()["data"][0]["command_id"],
        older.json()["data"][0]["command_id"]
    );
    app.get(format!("{path}?view=current&action_id={first_id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.revision", 3);
    app.get(&path)
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 6);
    app.assert_database_count("incident_revisions", 1).await;
    Ok(())
}

#[laravel::test]
async fn action_views_enforce_read_access_and_scope_history_to_its_incident(app: Application) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}/actions", incident["id"]);
    let action = app
        .post(&path)
        .token(&s.token)
        .json(json!({"command_id":str::uuid(),"description":"Comprobación"}))
        .await;
    action.assert_ok();
    let action_id = action.json()["action_id"].as_str().unwrap().to_string();
    let (_, reader) = api_tokens::issue(s.actor, "Lector actuaciones", false, false, false, 30).await?;
    for query in ["view=current".to_string(), format!("action_id={action_id}")] {
        app.get(format!("{path}?{query}"))
            .header("Accept", "application/json")
            .await
            .assert_status(401);
        app.get(format!("{path}?{query}"))
            .token(&reader)
            .await
            .assert_ok()
            .assert_json_count_at("data", 1);
    }
    app.post(&path)
        .token(&reader)
        .json(json!({"command_id":str::uuid(),"description":"No autorizado"}))
        .await
        .assert_status(403);
    app.patch(format!("{path}/{action_id}"))
        .token(&reader)
        .json(json!({"command_id":str::uuid(),"description":"No autorizado"}))
        .await
        .assert_status(403);
    let other = create(&app, &s).await;
    app.get(format!("/api/incidents/{}/actions?action_id={action_id}", other["id"]))
        .token(&reader)
        .await
        .assert_status(404);
    app.get(format!("{path}?view=current&action_id={}", str::uuid()))
        .token(&reader)
        .await
        .assert_status(404);
    app.get("/api/incidents/9223372036854775807/actions?view=current")
        .token(&reader)
        .await
        .assert_status(404);
    app.assert_database_count("incident_action_revisions", 1).await;
    Ok(())
}

#[laravel::test]
async fn action_corrections_replay_receipts_and_detect_stale_edits_without_personal_attribution(
    app: Application,
) -> laravel::Result<()> {
    let s = setup(&app).await?;
    let incident = create(&app, &s).await;
    let path = format!("/api/incidents/{}/actions", incident["id"]);
    let key = str::uuid().to_string();
    let original = json!({"command_id":key,"description":"Primera comprobación"});
    let first = app.post(&path).token(&s.token).json(original.clone()).await;
    first.assert_ok();
    app.post(&path)
        .token(&s.token)
        .json(original)
        .await
        .assert_ok()
        .assert_exact_json(first.json());
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Corrector') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, editor) = api_tokens::issue(actor, "Correcciones", false, false, true, 30).await?;
    let action_id = first.json()["action_id"].as_str().unwrap().to_string();
    let edit_path = format!("{path}/{action_id}");
    let edit_key = str::uuid().to_string();
    let corrected = json!({"command_id":edit_key,"expected_revision":1,"description":"Comprobación corregida"});
    let edit = app.patch(&edit_path).token(&editor).json(corrected.clone()).await;
    edit.assert_ok().assert_json_path("revision", 2);
    app.patch(&edit_path)
        .token(&editor)
        .json(corrected.clone())
        .await
        .assert_ok()
        .assert_exact_json(edit.json());
    app.patch(&edit_path)
        .token(&editor)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"description":"Comprobación corregida"}))
        .await
        .assert_status(409);
    app.patch(&edit_path)
        .token(&editor)
        .json(json!({"command_id":edit_key,"expected_revision":1,"description":"Contenido distinto"}))
        .await
        .assert_status(409);
    app.patch(&edit_path)
        .token(&s.token)
        .json(corrected)
        .await
        .assert_ok()
        .assert_exact_json(edit.json());
    app.get(format!("{path}?view=current"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_missing_path("data.0.actor_id")
        .assert_json_missing_path("data.0.actor_name")
        .assert_json_path("data.0.revision", 2);
    app.get(format!("{path}?action_id={action_id}"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_missing_path("data.1.actor_id")
        .assert_json_path("data.1.description", "Primera comprobación");
    app.assert_database_count("incident_action_revisions", 2).await;
    let attributed = db::query!(
        "SELECT EXISTS(SELECT 1 FROM incident_action_revisions r JOIN production_commands c ON r.command_id=c.id
        WHERE r.actor_id IN ({actor},{s.actor}) OR c.actor_id IN ({actor},{s.actor}) OR jsonb_exists(c.payload,'actor_id'))"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(attributed, Some(false));
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}
