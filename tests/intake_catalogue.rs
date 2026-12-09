use app::actions::api_tokens;
use laravel::{db, str, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn compulsory_entry_and_pending_destinations_cannot_be_archived(app: Application) -> laravel::Result<()> {
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES ('person','Intake catalogue operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Intake catalogue", true, true, true, 30).await?;
    let initial = db::query!("SELECT id FROM chambers WHERE code='villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/api/chambers/{initial}/archive")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Cannot remove the compulsory first chamber"}))
        .await.assert_status(409);
    app.assert_database_has(
        "chambers",
        json!({"id":initial,"archived_at":null,"catalogue_revision":0}),
    )
    .await;

    let destination = db::query!(
        "SELECT id FROM chambers WHERE kind='chamber' AND id<>{initial} AND archived_at IS NULL ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let today = app::actions::production_commands::today()?;
    app.post("/api/lots").token(&token)
        .json(json!({"command_id":str::uuid(),"code":"PENDING-INITIAL-TRANSFER","quantity":"10","occurred_on":today,"destination_id":destination,"reason":"Schedule a compulsory first transfer"}))
        .await.assert_ok();
    app.post(format!("/api/chambers/{destination}/archive")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"Destination is reserved by a pending intake"}))
        .await.assert_status(409);
    app.assert_database_has(
        "chambers",
        json!({"id":destination,"archived_at":null,"catalogue_revision":0}),
    )
    .await;
    let next_destination = db::query!(
        "SELECT id FROM chambers WHERE kind='chamber' AND id<>{initial}
        AND id<>{destination} AND archived_at IS NULL ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let lot = db::query!("SELECT id FROM lots WHERE code='PENDING-INITIAL-TRANSFER'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let route_revision = app::actions::movement_replay::route_revision(lot).await?;
    app.patch(format!("/api/lots/{lot}/intake"))
        .token(&token)
        .json(
            json!({"command_id":str::uuid(),"expected_revision":0,"expected_route_revision":route_revision,
            "destination_id":next_destination,"reason":"Correct the pending destination"}),
        )
        .await
        .assert_ok();
    app.post(format!("/api/chambers/{destination}/archive")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"The corrected intake released this chamber"}))
        .await.assert_ok();
    app.post(format!("/api/chambers/{next_destination}/archive")).token(&token)
        .json(json!({"command_id":str::uuid(),"expected_revision":0,"reason":"The replacement destination is now reserved"}))
        .await.assert_status(409);
    Ok(())
}
