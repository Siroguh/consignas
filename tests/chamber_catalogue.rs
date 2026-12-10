use app::actions::{api_tokens, chamber_plans, chambers, plans, production};
use app::models::Chamber;
use laravel::{db, str, testing::prelude::*};
use serde_json::Value;

async fn operator(write: bool) -> laravel::Result<(i64, String)> {
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Chamber operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Chamber catalogue tests", write, false, false, 30).await?;
    Ok((actor, token))
}

fn registration(code: &str, kind: &str) -> Value {
    json!({"command_id": str::uuid(), "code": code, "kind": kind,
        "name": "New location", "reason": "Register a physical location"})
}

fn rename(revision: i32) -> Value {
    json!({"command_id": str::uuid(), "expected_revision": revision,
        "name": "North location", "reason": "Correct the displayed name"})
}

fn archive_command(revision: i32) -> Value {
    json!({"command_id": str::uuid(), "expected_revision": revision, "reason": "Update catalogue availability"})
}

#[laravel::test]
async fn empty_locations_archive_and_restore_with_replay_and_reader_access(app: Application) -> laravel::Result<()> {
    let (_, token) = operator(true).await?;
    let (_, reader) = operator(false).await?;
    for kind in ["chamber", "storage"] {
        let response = app
            .post("/api/chambers")
            .token(&token)
            .json(registration(kind, kind))
            .await;
        response.assert_ok();
        let id = response.json()["id"].as_i64().unwrap();
        let path = format!("/api/chambers/{id}");
        let archive = format!("{path}/archive");
        let input = archive_command(1);
        let response = app.post(&archive).token(&token).json(input.clone()).await;
        response.assert_ok().assert_json_path("catalogue_revision", 2);
        let archived = response.json();
        assert!(archived["archived_at"].is_string());
        app.get(&path)
            .token(&reader)
            .await
            .assert_ok()
            .assert_exact_json(archived.clone());
        let list = app.get("/api/chambers?per_page=100").token(&reader).await;
        list.assert_ok();
        assert!(
            list.json()["data"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["id"] != id)
        );
        let list = app
            .get("/api/chambers?per_page=100&include_archived=true")
            .token(&reader)
            .await;
        list.assert_ok();
        assert!(
            list.json()["data"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == id)
        );
        app.post(&archive)
            .token(&token)
            .json(archive_command(2))
            .await
            .assert_status(409);
        app.delete(&archive)
            .token(&token)
            .json(archive_command(1))
            .await
            .assert_status(409);
        let restore = archive_command(2);
        let restored = app.delete(&archive).token(&token).json(restore.clone()).await;
        restored
            .assert_ok()
            .assert_json_path("archived_at", Value::Null)
            .assert_json_path("catalogue_revision", 3);
        app.delete(&archive)
            .token(&token)
            .json(restore)
            .await
            .assert_ok()
            .assert_exact_json(restored.json());
        app.post(&archive)
            .token(&token)
            .json(input)
            .await
            .assert_ok()
            .assert_exact_json(archived);
        app.get(&path)
            .token(&reader)
            .await
            .assert_ok()
            .assert_json_path("archived_at", Value::Null);
        app.get(format!("{path}/changes"))
            .token(&reader)
            .await
            .assert_ok()
            .assert_json_path("data.0.operation", "restored")
            .assert_json_path("data.1.operation", "archived")
            .assert_json_count_at("data", 3);
    }
    Ok(())
}

#[laravel::test]
async fn archive_and_restore_enforce_permissions_validation_and_terminal_protection(
    app: Application,
) -> laravel::Result<()> {
    let (_, reader) = operator(false).await?;
    let (_, writer) = operator(true).await?;
    let chamber = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-102"))
        .first()
        .await?
        .unwrap();
    let path = format!("/api/chambers/{}/archive", chamber.id);
    app.post(&path).json(archive_command(0)).await.assert_status(401);
    app.delete(&path).json(archive_command(0)).await.assert_status(401);
    app.post(&path)
        .token(&reader)
        .json(archive_command(0))
        .await
        .assert_status(403);
    app.delete(&path)
        .token(&reader)
        .json(archive_command(0))
        .await
        .assert_status(403);
    app.delete(&path)
        .token(&writer)
        .json(archive_command(0))
        .await
        .assert_status(409);
    let terminal = Chamber::query()
        .filter(Chamber::kind.eq("terminal"))
        .first()
        .await?
        .unwrap();
    let terminal_path = format!("/api/chambers/{}/archive", terminal.id);
    app.post(&terminal_path)
        .token(&writer)
        .json(archive_command(0))
        .await
        .assert_status(409);
    app.delete(&terminal_path)
        .token(&writer)
        .json(archive_command(0))
        .await
        .assert_status(409);
    for (field, value) in [("reason", json!("")), ("expected_revision", json!(-1))] {
        let mut input = archive_command(0);
        input[field] = value;
        app.post(&path)
            .token(&writer)
            .json(input.clone())
            .await
            .assert_invalid(&[field]);
        app.delete(&path)
            .token(&writer)
            .json(input)
            .await
            .assert_invalid(&[field]);
    }
    app.assert_database_count("chamber_changes", 0).await;
    Ok(())
}

#[laravel::test]
async fn chamber_creation_and_rename_replay_original_receipts_and_keep_attributed_history(
    app: Application,
) -> laravel::Result<()> {
    let (actor, token) = operator(true).await?;
    let input = registration("new-chamber", "chamber");
    let response = app.post("/api/chambers").token(&token).json(input.clone()).await;
    response.assert_ok().assert_json_path("catalogue_revision", 1);
    let original = response.json();
    let id = original["id"].as_i64().unwrap();
    let path = format!("/api/chambers/{id}");
    let change = rename(1);
    let response = app.patch(&path).token(&token).json(change.clone()).await;
    response
        .assert_ok()
        .assert_json_path("name", "North location")
        .assert_json_path("catalogue_revision", 2);
    app.patch(&path)
        .token(&token)
        .json(change.clone())
        .await
        .assert_ok()
        .assert_exact_json(response.json());
    app.post("/api/chambers")
        .token(&token)
        .json(input.clone())
        .await
        .assert_ok()
        .assert_exact_json(original);
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("name", "North location")
        .assert_json_path("code", "new-chamber");

    app.patch(&path).token(&token).json(rename(1)).await.assert_status(409);
    let mut conflicting = change;
    conflicting["name"] = json!("A different intent");
    app.patch(&path)
        .token(&token)
        .json(conflicting)
        .await
        .assert_status(409);
    let mut conflicting = input;
    conflicting["code"] = json!("different-code");
    app.post("/api/chambers")
        .token(&token)
        .json(conflicting)
        .await
        .assert_status(409);
    app.post("/api/chambers")
        .token(&token)
        .json(registration("new-chamber", "storage"))
        .await
        .assert_status(409);

    app.get(format!("{path}/changes?limit=1"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.actor_id", actor)
        .assert_json_path("data.0.operation", "renamed")
        .assert_json_path("data.0.before.name", "New location")
        .assert_json_path("data.0.after.name", "North location")
        .assert_json_path("next_before", 2);
    app.get(format!("{path}/changes?limit=1&before=2"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.operation", "created")
        .assert_json_path("data.0.before", Value::Null)
        .assert_json_path("next_before", Value::Null);
    app.assert_database_count("chamber_changes", 2).await;
    Ok(())
}

#[laravel::test]
async fn chamber_commands_cannot_be_reused_for_another_actor_location_or_operation(
    app: Application,
) -> laravel::Result<()> {
    let (_, token) = operator(true).await?;
    let (_, other_token) = operator(true).await?;
    let input = registration("storage-north", "storage");
    let response = app.post("/api/chambers").token(&token).json(input.clone()).await;
    response.assert_ok().assert_json_path("kind", "storage");
    let id = response.json()["id"].as_i64().unwrap();
    app.post("/api/chambers")
        .token(&other_token)
        .json(input.clone())
        .await
        .assert_status(409);
    let mut change = rename(1);
    change["command_id"] = input["command_id"].clone();
    app.patch(format!("/api/chambers/{id}"))
        .token(&token)
        .json(change)
        .await
        .assert_status(409);
    let change = rename(1);
    app.patch(format!("/api/chambers/{id}"))
        .token(&token)
        .json(change.clone())
        .await
        .assert_ok();
    let other = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-102"))
        .first()
        .await?
        .unwrap();
    app.patch(format!("/api/chambers/{}", other.id))
        .token(&token)
        .json(change)
        .await
        .assert_status(409);
    app.assert_database_count("chamber_changes", 2).await;
    Ok(())
}

#[laravel::test]
async fn chamber_writes_enforce_permissions_and_reject_identity_and_terminal_changes(
    app: Application,
) -> laravel::Result<()> {
    let (_, reader) = operator(false).await?;
    let (_, writer) = operator(true).await?;
    let chamber = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-102"))
        .first()
        .await?
        .unwrap();
    let path = format!("/api/chambers/{}", chamber.id);
    app.post("/api/chambers")
        .json(registration("new", "chamber"))
        .await
        .assert_status(401);
    app.patch(&path).json(rename(0)).await.assert_status(401);
    app.get(format!("{path}/changes"))
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    app.post("/api/chambers")
        .token(&reader)
        .json(registration("new", "chamber"))
        .await
        .assert_status(403);
    app.patch(&path).token(&reader).json(rename(0)).await.assert_status(403);
    for (field, value) in [
        ("code", json!("rewritten")),
        ("kind", json!("storage")),
        ("actor_id", json!(123)),
        ("archived_at", json!(null)),
    ] {
        let mut input = rename(0);
        input[field] = value;
        app.patch(&path).token(&writer).json(input).await.assert_status(422);
    }
    for (field, value) in [
        ("name", json!("")),
        ("reason", json!("")),
        ("expected_revision", json!(-1)),
        ("expected_revision", json!(i32::MAX)),
    ] {
        let mut input = rename(0);
        input[field] = value;
        app.patch(&path)
            .token(&writer)
            .json(input)
            .await
            .assert_invalid(&[field]);
    }
    for (field, value) in [
        ("code", json!("")),
        ("name", json!("")),
        ("kind", json!("terminal")),
        ("reason", json!("")),
    ] {
        let mut input = registration("new", "chamber");
        input[field] = value;
        app.post("/api/chambers")
            .token(&writer)
            .json(input)
            .await
            .assert_invalid(&[field]);
    }
    let terminal = Chamber::query()
        .filter(Chamber::kind.eq("terminal"))
        .first()
        .await?
        .unwrap();
    app.patch(format!("/api/chambers/{}", terminal.id))
        .token(&writer)
        .json(rename(0))
        .await
        .assert_status(409);
    app.patch("/api/chambers/999999999")
        .token(&writer)
        .json(rename(0))
        .await
        .assert_status(404);
    app.get("/api/chambers/999999999/changes")
        .token(&reader)
        .await
        .assert_status(404);
    app.get(format!("{path}/changes"))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.assert_database_count("chamber_changes", 0).await;
    Ok(())
}

#[laravel::test]
async fn archived_chambers_can_be_renamed_without_reactivation_or_code_reuse(app: Application) -> laravel::Result<()> {
    let (_, token) = operator(true).await?;
    let archived = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-105"))
        .first()
        .await?
        .unwrap();
    let path = format!("/api/chambers/{}", archived.id);
    app.patch(&path)
        .token(&token)
        .json(rename(0))
        .await
        .assert_ok()
        .assert_json_path("catalogue_revision", 1);
    let changed = Chamber::find_or_fail(archived.id).await?;
    assert_eq!(changed.archived_at, archived.archived_at);
    assert_eq!(changed.code, archived.code);
    app.post("/api/chambers")
        .token(&token)
        .json(registration(&archived.code, "chamber"))
        .await
        .assert_status(409);
    app.get(&path)
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("name", "North location");
    app.assert_database_count("chamber_changes", 1).await;
    Ok(())
}

#[laravel::test]
async fn renaming_an_occupied_chamber_preserves_its_plan_reference_and_control(
    app: Application,
) -> laravel::Result<()> {
    let (actor, token) = operator(true).await?;
    let (_, production_token) = api_tokens::issue(actor, "Plan and production setup", false, true, true, 30).await?;
    let chamber = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-103"))
        .first()
        .await?
        .unwrap();
    let template = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "catalogue-plan".into(),
            name: "Catalogue test".into(),
            reason: "Plan fixture".into(),
        },
    )
    .await?;
    plans::publish(template.id, actor, &plans::Publication {
        command_id: str::uuid(), expected_revision: 0, title: "Initial".into(), reason: "Plan fixture".into(),
        steps: serde_json::from_value(json!([{"name":"Storage", "duration_days":null, "temperature_min":"2", "temperature_max":"8", "humidity_min":"60", "humidity_max":"80"}]))?,
    }).await?;
    let owned = plans::copy_to_chamber(chamber.id, template.id, actor, str::uuid(), "Assign owned plan").await?;
    let today = app::actions::production_commands::today()?;
    let reception = production::receive(
        actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "CATALOGUE-LOT".into(),
            created_on: today,
            quantity: "10".into(),
            unit: "pieces".into(),
            chamber_id: chamber.id,
            occurred_on: today,
            reason: "Occupy chamber with legacy lot".into(),
        },
    )
    .await?;
    let before = db::query!("SELECT to_jsonb(c) FROM chamber_controls c WHERE chamber_id = {chamber.id}")
        .scalar::<Value>()
        .await?
        .unwrap();
    let portions =
        db::query!("SELECT jsonb_agg(to_jsonb(p) ORDER BY id) FROM lot_portions p WHERE chamber_id = {chamber.id}")
            .scalar::<Value>()
            .await?
            .unwrap();
    app.patch(format!("/api/chambers/{}", chamber.id))
        .token(&token)
        .json(rename(0))
        .await
        .assert_ok();
    let after = db::query!("SELECT to_jsonb(c) FROM chamber_controls c WHERE chamber_id = {chamber.id}")
        .scalar::<Value>()
        .await?
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(before["reference_lot_id"], reception["lot_id"]);
    assert_eq!(
        db::query!("SELECT jsonb_agg(to_jsonb(p) ORDER BY id) FROM lot_portions p WHERE chamber_id = {chamber.id}")
            .scalar::<Value>()
            .await?
            .unwrap(),
        portions
    );
    assert_eq!(
        chamber_plans::resolve_at(chamber.id, None, laravel::now().timestamp())
            .await?
            .plan_version_id,
        owned["id"].as_i64()
    );
    let plan = db::query!("SELECT id FROM plans WHERE chamber_id = {chamber.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(Some(plan), owned["plan_id"].as_i64());

    let catalogue_command = chambers::Command {
        command_id: str::uuid(),
        expected_revision: 1,
        reason: "Archive after emptying".into(),
    };
    assert!(chambers::archive(chamber.id, actor, &catalogue_command).await.is_err());
    app.post(format!("/api/chambers/{}/manual-setpoints", chamber.id))
        .token(&production_token)
        .json(
            json!({"command_id":str::uuid(),"expected_revision":before["revision"],"reason":"Manual control",
            "limits":{"temperature_min":"3","temperature_max":"7","humidity_min":"65","humidity_max":"75"}}),
        )
        .await
        .assert_ok()
        .assert_json_path("state.mode", "manual");
    assert!(chambers::archive(chamber.id, actor, &catalogue_command).await.is_err());
    let terminal = Chamber::query()
        .filter(Chamber::kind.eq("terminal"))
        .first()
        .await?
        .unwrap();
    let moved = app
        .post(format!("/api/lot-portions/{}/movements", reception["portion_id"]))
        .token(&production_token)
        .json(json!({"command_id":str::uuid(), "destination_id":terminal.id,
            "quantity":"10", "occurred_on":today,"reason":"Empty chamber"}))
        .await;
    moved.assert_ok();
    let control = db::query!("SELECT to_jsonb(c) FROM chamber_controls c WHERE chamber_id = {chamber.id}")
        .scalar::<Value>()
        .await?
        .unwrap();
    assert!(control["reference_lot_id"].is_null());
    assert!(control["active_manual_id"].is_null());
    let history = db::query!("SELECT count(*) FROM chamber_setpoint_history WHERE chamber_id = {chamber.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let archived = chambers::archive(chamber.id, actor, &catalogue_command).await?;
    assert_eq!(archived["catalogue_revision"], 2);
    assert_eq!(
        db::query!("SELECT to_jsonb(c) FROM chamber_controls c WHERE chamber_id = {chamber.id}")
            .scalar::<Value>()
            .await?
            .unwrap(),
        control
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM chamber_setpoint_history WHERE chamber_id = {chamber.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        history
    );
    assert_eq!(
        chamber_plans::resolve_at(chamber.id, None, laravel::now().timestamp())
            .await?
            .plan_version_id,
        owned["id"].as_i64()
    );
    let other = Chamber::query()
        .filter(Chamber::code.eq("villarroya-01-01-104"))
        .first()
        .await?
        .unwrap();
    app.post("/api/lots")
        .token(&production_token)
        .json(json!({"command_id":str::uuid(), "code":"BLOCKED",
            "quantity":"1","unit":"pieces","destination_id":chamber.id,"occurred_on":today,"reason":"New entry"}))
        .await
        .assert_status(422);
    let incoming = production::receive(
        actor,
        &production::Reception {
            command_id: str::uuid(),
            code: "INCOMING".into(),
            created_on: today,
            quantity: "1".into(),
            unit: "pieces".into(),
            chamber_id: other.id,
            occurred_on: today,
            reason: "Legacy lot elsewhere".into(),
        },
    )
    .await?;
    app.post(format!("/api/lot-portions/{}/movements", incoming["portion_id"]))
        .token(&production_token)
        .json(json!({"command_id":str::uuid(),"destination_id":chamber.id,
            "quantity":"1","occurred_on":today,"reason":"New incoming movement"}))
        .await
        .assert_status(422);

    let lot = reception["lot_id"].as_i64().unwrap();
    let route_revision = app::actions::movement_replay::route_revision(lot).await?;
    app.patch(format!("/api/lots/{lot}")).token(&production_token).json(json!({"command_id":str::uuid(),
        "expected_revision":0,"expected_route_revision":route_revision,"code":"CORRECTED-HISTORICAL","reason":"Correct historical lot"}))
        .await.assert_ok();
    let cancellation = json!({"command_id":str::uuid(),"expected_revision":0,"status":"cancelled","destination_id":null,
            "quantity":null,"occurred_on":today,"reason":"Correct mistaken departure","reference_choices":[],"descendants":[]});
    app.post(format!("/api/movements/{}/revisions", moved.json()["operation_id"]))
        .token(&production_token)
        .json(cancellation.clone())
        .await
        .assert_status(422);
    assert!(Chamber::find_or_fail(chamber.id).await?.archived_at.is_some());
    chambers::restore(
        chamber.id,
        actor,
        &chambers::Command {
            command_id: str::uuid(),
            expected_revision: 2,
            reason: "Reopen corrected location".into(),
        },
    )
    .await?;
    app.post(format!("/api/movements/{}/revisions", moved.json()["operation_id"]))
        .token(&production_token)
        .json(cancellation)
        .await
        .assert_ok()
        .assert_json_path("status", "cancelled");
    app.assert_database_has(
        "chamber_controls",
        json!({"chamber_id":chamber.id,"reference_lot_id":lot}),
    )
    .await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn chamber_identity_terminal_and_audit_are_protected_at_the_database(app: Application) -> laravel::Result<()> {
    let (_, token) = operator(true).await?;
    let response = app
        .post("/api/chambers")
        .token(&token)
        .json(registration("identity-protected", "storage"))
        .await;
    response.assert_ok();
    let id = response.json()["id"].as_i64().unwrap();
    let terminal = Chamber::query()
        .filter(Chamber::kind.eq("terminal"))
        .first()
        .await?
        .unwrap()
        .id;
    for (sql, target) in [
        ("UPDATE chambers SET code = 'rewritten' WHERE id = $1", id),
        ("UPDATE chambers SET kind = 'chamber' WHERE id = $1", id),
        (
            "UPDATE chambers SET name = 'Rewritten terminal' WHERE id = $1",
            terminal,
        ),
        (
            "UPDATE chambers SET archived_at = CURRENT_TIMESTAMP WHERE id = $1",
            terminal,
        ),
        ("DELETE FROM chambers WHERE id = $1", terminal),
        ("DELETE FROM chambers WHERE id = $1", id),
        (
            "UPDATE chamber_changes SET reason = 'Rewritten' WHERE chamber_id = $1",
            id,
        ),
        ("DELETE FROM chamber_changes WHERE chamber_id = $1", id),
    ] {
        let result: laravel::Result<()> = db::transaction(async |tx| {
            tx.query(sql).bind(target).statement().await?;
            Ok(())
        })
        .await;
        assert!(result.is_err(), "Must reject {sql}");
    }
    app.assert_database_count("chamber_changes", 1).await;
    Ok(())
}

#[laravel::test]
async fn chamber_actions_reject_invalid_direct_calls_and_rollback_when_audit_cannot_be_recorded(
    app: Application,
) -> laravel::Result<()> {
    let (actor, _) = operator(true).await?;
    let mut input = chambers::Registration {
        command_id: str::uuid(),
        code: "rolled-back".into(),
        name: "Location".into(),
        kind: "terminal".into(),
        reason: "Fixture".into(),
    };
    assert!(chambers::register(actor, &input).await.is_err());
    input.kind = "chamber".into();
    assert!(chambers::register(-1, &input).await.is_err());
    app.assert_database_missing("chambers", json!({"code":"rolled-back"}))
        .await;
    let room = chambers::register(actor, &input).await?;
    let id = room["id"].as_i64().unwrap();
    assert!(
        chambers::rename(
            id,
            -1,
            &chambers::Rename {
                command_id: str::uuid(),
                expected_revision: 1,
                name: "Must roll back".into(),
                reason: "Fixture".into(),
            }
        )
        .await
        .is_err()
    );
    app.assert_database_has("chambers", json!({"id":id,"name":"Location","catalogue_revision":1}))
        .await;
    app.assert_database_count("chamber_changes", 1).await;
    Ok(())
}
