use app::actions::api_tokens;
use laravel::{db, str, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn changing_a_lot_code_keeps_its_receipt_and_route_and_rejects_stale_edits(
    app: Application,
) -> laravel::Result<()> {
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Lot operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Lots", false, false, true, 30).await?;
    let (_, reader) = api_tokens::issue(actor, "Read", false, false, false, 30).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let on = app::actions::production_commands::today()?;
    let receipt=app.post("/api/lots").token(&token).json(json!({"command_id":str::uuid(),"code":"Original","quantity":"12","occurred_on":on,"destination_id":chamber,"reason":"Receipt"})).await;
    receipt.assert_ok();
    let path = format!("/api/lots/{}", receipt.json()["lot_id"]);
    let route = app.get(format!("{path}/route")).token(&token).await.json();
    let mut body = json!({"command_id":str::uuid(),"code":"Final","expected_revision":0,"expected_route_revision":route["route_revision"],"reason":"Correct label"});
    app.patch(&path).json(body.clone()).await.assert_status(401);
    app.patch(&path)
        .token(&reader)
        .json(body.clone())
        .await
        .assert_status(403);
    let saved = app.patch(&path).token(&token).json(body.clone()).await;
    saved
        .assert_ok()
        .assert_json_path("data.code", "Final")
        .assert_json_path("data.created_on", on.to_string());
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(saved.json());
    body["code"] = json!("Other");
    app.patch(&path)
        .token(&token)
        .json(body.clone())
        .await
        .assert_status(409);
    body["command_id"] = json!(str::uuid());
    app.patch(&path).token(&token).json(body).await.assert_status(409);
    app.get(format!("{path}/revisions/0"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("code", "Original")
        .assert_json_path("receipt", receipt.json());
    app.get(format!("{path}/revisions/1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_missing_path("actor_id");
    app.get(format!("{path}/route"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("movements", route["movements"].clone());
    Ok(())
}
