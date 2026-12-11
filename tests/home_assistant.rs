use app::actions::api_tokens;
use laravel::{db, str, testing::prelude::*};
use serde_json::Value;

async fn token(write: bool) -> laravel::Result<String> {
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Home Assistant operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    Ok(api_tokens::issue(actor, "Cards", write, write, write, 30).await?.1)
}

#[laravel::test]
async fn ha_operator_permissions_and_forms_share_the_application_contract(app: Application) -> laravel::Result<()> {
    app.get("/api/home-assistant/operations").await.assert_unauthorized();
    let read = token(false).await?;
    let catalog = app.get("/api/home-assistant/operations").token(&read).await;
    catalog.assert_ok();
    assert!(
        catalog.json()["operations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|op| op["method"] == "get")
    );
    app.get("/api/home-assistant/forms/post-lots")
        .token(&read)
        .await
        .assert_forbidden();
    app.post("/api/home-assistant/workspace/lots")
        .token(&read)
        .json(json!({"command_id":str::uuid()}))
        .await
        .assert_forbidden();
    let write = token(true).await?;
    for op in app::http::workspace::operations::all()
        .into_iter()
        .filter(|op| !op.legacy())
    {
        app.get(format!("/api/home-assistant/forms/{}", op.id))
            .token(&write)
            .await
            .assert_ok()
            .assert_json_path("kind", "form");
    }
    app.get("/api/home-assistant/forms/get-lots-lot?lot=0")
        .token(&write)
        .await
        .assert_unprocessable();
    app.get("/api/home-assistant/forms/get-lots-lot?other=1")
        .token(&write)
        .await
        .assert_unprocessable();
    app.get("/api/home-assistant/workspace/chambers")
        .token(&write)
        .await
        .assert_ok()
        .assert_json_path("kind", "resource");
    Ok(())
}

#[laravel::test]
async fn ha_cards_receive_idempotent_receipts_and_native_pagination(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-10T10:00:00Z".parse::<laravel::time::Timestamp>()?);
    let token = token(true).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-407'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let input = json!({"command_id":str::uuid(),"code":"HA-LOT","quantity":"12","destination_id":destination.to_string(),"occurred_on":"2026-11-12","reason":"Recepción desde HA"});
    let response = app
        .post("/api/home-assistant/workspace/lots")
        .token(&token)
        .json(input.clone())
        .await;
    response
        .assert_ok()
        .assert_json_path("kind", "receipt")
        .assert_json_path("command_id", input["command_id"].clone());
    let retry = app
        .post("/api/home-assistant/workspace/lots")
        .token(&token)
        .json(input)
        .await;
    retry.assert_ok();
    assert_eq!(retry.json(), response.json());
    app.assert_database_count("lots", 1).await;
    app.get("/api/home-assistant/workspace/chambers?per_page=1")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("pagination.0.label", "Página siguiente");
    let lot = response.json()["data"]["lot_id"].as_i64().unwrap();
    app.get(format!("/api/home-assistant/workspace/lots/{lot}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("title", "Ficha del lote · HA-LOT")
        .assert_json_path("data.data.code", "HA-LOT");
    let trace = app
        .get(format!("/api/home-assistant/workspace/lots/{lot}/trace"))
        .token(&token)
        .await;
    trace.assert_ok();
    let rendered = trace.json()["content"].to_string();
    assert!(rendered.contains("Home Assistant operator"));
    assert!(rendered.contains("12/11/2026"));
    assert!(rendered.contains("HA-LOT"));
    app.get(format!("/api/home-assistant/forms/patch-lots-lot?lot={lot}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("title", "Corregir lote · HA-LOT");
    Ok(())
}

#[laravel::test]
async fn ha_review_requires_the_concrete_descendant_preview(app: Application) -> laravel::Result<()> {
    app.travel_to("2026-12-10T10:00:00Z".parse::<laravel::time::Timestamp>()?);
    let token = token(true).await?;
    let destination = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-407'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let other = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let response=app.post("/api/home-assistant/workspace/lot-registrations").token(&token).json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Histórico","document":{"code":"HA-HISTORY","quantity":"100","received_on":"2026-11-12","destination_id":destination,"current_confirmed":true,"movements":[{"input":"intake","quantity":"40","destination_id":other,"occurred_on":"2026-12-01"}]}})).await;
    response.assert_ok();
    let id = response.json()["data"]["registration_id"].as_i64().unwrap();
    let publish = app
        .post(format!(
            "/api/home-assistant/workspace/lot-registrations/{id}/publication"
        ))
        .token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":1,"reason":"Confirmar distribución"}))
        .await;
    publish.assert_ok();
    let lot = publish.json()["data"]["lot_id"].as_i64().unwrap();
    let revision = app::actions::movement_replay::route_revision(lot).await?;
    let input = json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":revision,"received_on":"2026-11-13","reason":"Corregir entrada"});
    let path = format!("/api/home-assistant/workspace/lots/{lot}/intake");
    let preview = app.patch(&path).token(&token).json(input.clone()).await;
    preview.assert_ok().assert_json_path("kind", "review");
    app.assert_database_count("lot_intake_revisions", 0).await;
    let mut confirmed: Value = preview.json()["input"].clone();
    confirmed["reviewed_changes"] = preview.json()["changes"].clone();
    app.patch(&path)
        .token(&token)
        .json(confirmed)
        .await
        .assert_ok()
        .assert_json_path("kind", "receipt");
    app.assert_database_count("lot_intake_revisions", 1).await;
    Ok(())
}
