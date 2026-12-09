use app::actions::api_tokens;
use laravel::{db, str, testing::prelude::*};

#[laravel::test]
async fn management_readers_can_inspect_active_and_archived_sources(app: Application) -> laravel::Result<()> {
    let installation = str::uuid();
    let source = db::query!(
        "INSERT INTO sources(installation_key, name) VALUES ({installation}, 'Enrolled source') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .unwrap();
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Source reader') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Source reader", false, false, false, 30).await?;
    let path = format!("/api/sources/{source}");
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("id", source)
        .assert_json_path("installation_key", installation.to_string())
        .assert_json_path("name", "Enrolled source")
        .assert_json_path("archived_at", serde_json::Value::Null);
    db::query!("UPDATE sources SET archived_at = CURRENT_TIMESTAMP WHERE id = {source}")
        .update()
        .await?;
    app.get("/api/sources")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("total", 0);
    let response = app.get(&path).token(&token).await;
    response.assert_ok().assert_json_path("id", source);
    assert!(response.json()["archived_at"].is_string());
    app.get("/api/sources?include_archived=true")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("total", 1);
    app.get("/api/sources/999999999").token(&token).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn source_details_require_live_management_credentials(app: Application) -> laravel::Result<()> {
    let installation = str::uuid();
    let source =
        db::query!("INSERT INTO sources(installation_key, name) VALUES ({installation}, 'Source') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap();
    let path = format!("/api/sources/{source}");
    app.get(&path)
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    app.get(&path)
        .token("unregistered-ingestion-credential")
        .await
        .assert_status(401);
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Source reader') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (id, token) = api_tokens::issue(actor, "Revoked reader", false, false, false, 30).await?;
    api_tokens::revoke(id).await?;
    app.get(&path).token(&token).await.assert_status(401);
    let (_, token) = api_tokens::issue(actor, "Expired reader", false, false, false, 1).await?;
    app.travel(1.days());
    app.get(&path).token(&token).await.assert_status(401);
    Ok(())
}
