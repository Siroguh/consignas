use app::actions::{api_tokens, chamber_plans, plans};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use serde_json::Value;

struct Setup {
    actor: i64,
    token: String,
    chamber: i64,
    plan: i64,
    version: i64,
}

fn steps(days: i32) -> Vec<plans::Step> {
    let rules = json!([
        {"metric": "temperature", "mode": "continuous", "permitted_below": "0", "permitted_above": "1", "duration_hours": "2", "window_hours": null},
        {"metric": "humidity", "mode": "cumulative", "permitted_below": "2", "permitted_above": "2", "duration_hours": "2", "window_hours": "8"}
    ]);
    serde_json::from_value(json!([
        {"name": "First", "duration_days": days, "temperature_min": "4.123456789012345678901234567890", "temperature_max": "8",
            "humidity_min": "60", "humidity_max": "80", "rules": rules},
        {"name": "Final", "duration_days": null, "temperature_min": "12", "temperature_max": "18",
            "humidity_min": "65", "humidity_max": "85", "rules": rules}
    ])).unwrap()
}

async fn setup() -> laravel::Result<Setup> {
    let actor = db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Chamber plans operator') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (_, token) = api_tokens::issue(actor, "Chamber plans", false, true, false, 30).await?;
    let chamber = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-102'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let plan = plans::register(
        actor,
        &plans::Registration {
            command_id: str::uuid(),
            code: "curacion".into(),
            name: "Curación".into(),
            reason: "Initial plan".into(),
        },
    )
    .await?
    .id;
    let version = plans::publish(
        plan,
        actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 0,
            title: "First edition".into(),
            reason: "Initial stages".into(),
            steps: steps(2),
        },
    )
    .await?;
    Ok(Setup {
        actor,
        token,
        chamber,
        plan,
        version,
    })
}

fn assignment(version: i64, revision: i32) -> Value {
    json!({"command_id": str::uuid(), "expected_revision": revision, "reason": "Assign from the selected date",
        "intervals": [{"plan_version_id": version, "starts_on": "2026-01-01", "ends_on": null}]})
}

#[laravel::test]
async fn dated_assignments_keep_authorship_and_retries_without_duplicating_work(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let path = format!("/api/chambers/{}/plan-revisions", s.chamber);
    let body = assignment(s.version, 0);
    let published = app.post(&path).token(&s.token).json(body.clone()).await;
    published
        .assert_ok()
        .assert_json_path("actor_id", s.actor)
        .assert_json_path("revision", 1)
        .assert_json_path("timezone", "Europe/Madrid")
        .assert_json_path("origin_day", 1)
        .assert_json_path("intervals.0.plan_version_id", s.version);
    app.post(&path)
        .token(&s.token)
        .json(body.clone())
        .await
        .assert_ok()
        .assert_exact_json(published.json());
    app.get(format!("{path}/1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_exact_json(published.json());
    app.post(&path)
        .token(&s.token)
        .json(assignment(s.version, 0))
        .await
        .assert_status(409);
    let mut changed = body;
    changed["reason"] = json!("A different correction");
    app.post(&path).token(&s.token).json(changed).await.assert_status(409);
    app.assert_database_count("chamber_plan_revisions", 1).await;
    app.assert_database_count("work_requests", 1).await;
    app.assert_database_has(
        "work_requests",
        json!({"chamber_plan_revision_id": published.json()["id"],
        "sensor_mapping_revision_id": null, "state": "pending"}),
    )
    .await;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
    Ok(())
}

#[laravel::test]
async fn new_plan_versions_require_explicit_assignment_and_old_calendars_remain_readable(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let path = format!("/api/chambers/{}/plan-revisions", s.chamber);
    let original_body = assignment(s.version, 0);
    let original = app.post(&path).token(&s.token).json(original_body.clone()).await;
    original.assert_ok();
    let next = plans::publish(
        s.plan,
        s.actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 1,
            title: "New edition".into(),
            reason: "Revised timing".into(),
            steps: steps(14),
        },
    )
    .await?;
    app.get(format!("/api/chambers/{}/plan?on=2026-12-10", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("assignment.plan_version_id", s.version);
    let body = json!({"command_id": str::uuid(), "expected_revision": 1, "reason": "Apply the new version on December 10",
    "intervals": [
        {"plan_version_id": next, "starts_on": "2026-12-10", "ends_on": null},
        {"plan_version_id": s.version, "starts_on": "2026-01-01", "ends_on": "2026-12-10"}
    ]});
    app.post(&path)
        .token(&s.token)
        .json(body)
        .await
        .assert_ok()
        .assert_json_path("revision", 2)
        .assert_json_path("previous_id", original.json()["id"].clone());
    app.get(format!("/api/chambers/{}/plan?on=2026-12-09", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("assignment.plan_version_id", s.version);
    app.get(format!("/api/chambers/{}/plan?on=2026-12-10", s.chamber))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("assignment.plan_version_id", next)
        .assert_json_path("assignment.revision", 2);
    app.get(format!("{path}/1/plan?on=2026-12-10"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("assignment.plan_version_id", s.version);
    app.post(&path)
        .token(&s.token)
        .json(original_body)
        .await
        .assert_ok()
        .assert_exact_json(original.json());
    app.get(format!("{path}?limit=1"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 2)
        .assert_json_path("next_before", 2);
    app.get(format!("{path}?limit=1&before=2"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("data.0.revision", 1)
        .assert_json_path("next_before", Value::Null);
    app.assert_database_count("work_requests", 2).await;
    Ok(())
}

#[laravel::test]
async fn assignment_gaps_and_withdrawals_are_explicit_and_never_erase_history(app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    let base = format!("/api/chambers/{}", s.chamber);
    app.get(format!("{base}/plan?on=2026-01-01"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "unassigned")
        .assert_json_path("assignment.revision", Value::Null);
    let mut body = assignment(s.version, 0);
    body["intervals"][0]["ends_on"] = json!("2026-02-01");
    body["intervals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"plan_version_id": s.version, "starts_on": "2026-03-01", "ends_on": null}));
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok();
    for (date, boundary) in [("2025-12-31", "2026-01-01"), ("2026-02-01", "2026-03-01")] {
        app.get(format!("{base}/plan?on={date}"))
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_path("status", "unassigned")
            .assert_json_path("assignment.revision", 1)
            .assert_json_path("assignment.next_assignment_boundary", boundary);
    }
    let mut empty = assignment(s.version, 1);
    empty["intervals"] = json!([]);
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(empty)
        .await
        .assert_ok();
    app.get(format!("{base}/plan?on=2026-03-01"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "unassigned")
        .assert_json_path("assignment.revision", 2);
    app.get(format!("{base}/plan-revisions/1/plan?on=2026-03-01"))
        .token(&s.token)
        .await
        .assert_ok()
        .assert_json_path("status", "assigned");
    app.get(format!(
        "{base}/plan-previews?revision=2&created_on=2026-01-01&on=2026-03-01"
    ))
    .token(&s.token)
    .await
    .assert_ok()
    .assert_json_path("natural_stage", Value::Null);
    Ok(())
}

#[laravel::test]
async fn plan_assignment_rejects_overlaps_invalid_versions_and_terminal_destinations(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let path = format!("/api/chambers/{}/plan-revisions", s.chamber);
    let mut overlap = assignment(s.version, 0);
    overlap["intervals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"plan_version_id": s.version, "starts_on": "2026-02-01", "ends_on": null}));
    app.post(&path)
        .token(&s.token)
        .json(overlap)
        .await
        .assert_invalid(&["intervals.1.starts_on"]);
    let mut invalid = assignment(s.version, 0);
    invalid["intervals"][0]["ends_on"] = json!("2026-01-01");
    app.post(&path)
        .token(&s.token)
        .json(invalid)
        .await
        .assert_invalid(&["intervals.0.ends_on"]);
    app.post(&path)
        .token(&s.token)
        .json(assignment(999999, 0))
        .await
        .assert_invalid(&["intervals"]);
    let mut invalid = assignment(s.version, 0);
    invalid["intervals"][0]["starts_on"] = json!("0000-01-01");
    app.post(&path)
        .token(&s.token)
        .json(invalid)
        .await
        .assert_invalid(&["intervals.0.starts_on"]);
    let terminal = db::query!("SELECT id FROM chambers WHERE kind = 'terminal'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post(format!("/api/chambers/{terminal}/plan-revisions"))
        .token(&s.token)
        .json(assignment(s.version, 0))
        .await
        .assert_invalid(&["chamber"]);
    app.assert_database_count("chamber_plan_revisions", 0).await;
    app.assert_database_count("chamber_plan_intervals", 0).await;
    app.assert_database_count("work_requests", 0).await;
    Ok(())
}

#[laravel::test]
async fn assignments_require_plan_permission_and_historical_lookups_are_scoped(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let (_, catalogue) = api_tokens::issue(s.actor, "Catalogue only", true, false, false, 30).await?;
    let base = format!("/api/chambers/{}", s.chamber);
    app.post(format!("{base}/plan-revisions"))
        .token(&catalogue)
        .json(assignment(s.version, 0))
        .await
        .assert_status(403);
    app.post(format!("{base}/plan-revisions"))
        .json(assignment(s.version, 0))
        .await
        .assert_status(401);
    for suffix in [
        "plan?on=2026-01-01",
        "plan-revisions",
        "plan-revisions/1",
        "plan-revisions/1/plan?on=2026-01-01",
        "plan-previews?revision=1&created_on=2026-01-01&on=2026-01-01",
    ] {
        app.get(format!("{base}/{suffix}"))
            .header("Accept", "application/json")
            .await
            .assert_status(401);
    }
    let mut spoofed = assignment(s.version, 0);
    spoofed["actor_id"] = json!(s.actor + 1);
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(spoofed)
        .await
        .assert_status(422);
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(assignment(s.version, 0))
        .await
        .assert_ok();
    let other = db::query!("SELECT id FROM chambers WHERE code = 'villarroya-01-01-103'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.get(format!("/api/chambers/{other}/plan-revisions/1/plan?on=2026-01-01"))
        .token(&s.token)
        .await
        .assert_status(404);
    app.get(format!("{base}/plan-revisions/999"))
        .token(&s.token)
        .await
        .assert_status(404);
    app.get(format!("{base}/plan-revisions/999/plan?on=2026-01-01"))
        .token(&s.token)
        .await
        .assert_status(404);
    app.get("/api/chambers/999999/plan?on=2026-01-01")
        .token(&s.token)
        .await
        .assert_status(404);
    app.get(format!("{base}/plan?on=2026-01-01"))
        .token(&catalogue)
        .await
        .assert_ok();
    for suffix in [
        "plan",
        "plan?on=bad",
        "plan-previews?created_on=2026-01-01&on=2026-01-01",
        "plan-previews?revision=1&created_on=2026-01-02&on=2026-01-01",
    ] {
        app.get(format!("{base}/{suffix}"))
            .token(&s.token)
            .await
            .assert_status(400);
    }
    Ok(())
}

#[laravel::test]
async fn stage_preview_uses_day_one_and_madrid_calendar_days_across_both_dst_changes(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let base = format!("/api/chambers/{}", s.chamber);
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(assignment(s.version, 0))
        .await
        .assert_ok();
    for (origin, second, third, start, end) in [
        (
            "2026-03-28",
            "2026-03-29",
            "2026-03-30",
            "2026-03-28T23:00:00Z",
            "2026-03-29T22:00:00Z",
        ),
        (
            "2026-10-24",
            "2026-10-25",
            "2026-10-26",
            "2026-10-24T22:00:00Z",
            "2026-10-25T23:00:00Z",
        ),
    ] {
        let url = format!("{base}/plan-previews?revision=1&created_on={origin}");
        app.get(format!("{url}&on={origin}"))
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_path("natural_stage.age_day", 1)
            .assert_json_path("natural_stage.definition.position", 1);
        app.get(format!("{url}&on={second}"))
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_path("natural_stage.age_day", 2)
            .assert_json_path("natural_stage.definition.position", 1)
            .assert_json_path("natural_stage.next_stage_on", third)
            .assert_json_path("natural_stage.next_stage_at", end)
            .assert_json_path("day_starts_at", start)
            .assert_json_path("day_ends_at", end)
            .assert_json_path(
                "natural_stage.definition.temperature_min",
                "4.123456789012345678901234567890",
            );
        app.get(format!("{url}&on={third}"))
            .token(&s.token)
            .await
            .assert_ok()
            .assert_json_path("natural_stage.age_day", 3)
            .assert_json_path("natural_stage.definition.position", 2)
            .assert_json_path("natural_stage.next_stage_on", Value::Null)
            .assert_json_path("natural_stage.definition.end_condition", "lot_finished");
    }
    Ok(())
}

#[laravel::test]
async fn changing_chamber_plans_keeps_the_lots_original_age_in_the_preview(app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    let base = format!("/api/chambers/{}", s.chamber);
    let next = plans::publish(
        s.plan,
        s.actor,
        &plans::Publication {
            command_id: str::uuid(),
            expected_revision: 1,
            title: "New edition".into(),
            reason: "Revised stages".into(),
            steps: steps(7),
        },
    )
    .await?;
    let body = json!({"command_id": str::uuid(), "expected_revision": 0, "reason": "Chosen change date",
        "intervals": [{"plan_version_id": s.version, "starts_on": "2026-01-01", "ends_on": "2026-01-10"},
            {"plan_version_id": next, "starts_on": "2026-01-10", "ends_on": null}]});
    app.post(format!("{base}/plan-revisions"))
        .token(&s.token)
        .json(body)
        .await
        .assert_ok();
    app.get(format!(
        "{base}/plan-previews?revision=1&created_on=2026-01-01&on=2026-01-10"
    ))
    .token(&s.token)
    .await
    .assert_ok()
    .assert_json_path("assignment.plan_version_id", next)
    .assert_json_path("natural_stage.age_day", 10)
    .assert_json_path("natural_stage.definition.position", 2)
    .assert_json_path("natural_stage.starts_on", "2026-01-08");
    Ok(())
}

#[laravel::test]
async fn immutable_chamber_calendars_and_work_roll_back_as_one_transaction(app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    let failed: laravel::Result<()> = db::transaction(async |_| {
        chamber_plans::publish(
            s.chamber,
            s.actor,
            &chamber_plans::Revision {
                command_id: str::uuid(),
                expected_revision: 0,
                reason: "Rolled back correction".into(),
                intervals: vec![chamber_plans::Interval {
                    plan_version_id: s.version,
                    starts_on: "2026-01-01".parse()?,
                    ends_on: None,
                }],
            },
        )
        .await?;
        Err(laravel::abort(409))
    })
    .await;
    assert!(failed.is_err());
    app.assert_database_count("work_requests", 0).await;
    app.assert_database_count("chamber_plan_revisions", 0).await;
    let published = app
        .post(format!("/api/chambers/{}/plan-revisions", s.chamber))
        .token(&s.token)
        .json(assignment(s.version, 0))
        .await;
    published.assert_ok();
    let rewritten: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE chamber_plan_revisions SET reason = 'Rewritten'")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(rewritten.is_err());
    let removed: laravel::Result<()> = db::transaction(async |_| {
        db::query!("DELETE FROM chamber_plan_intervals").delete().await?;
        Ok(())
    })
    .await;
    assert!(removed.is_err());
    let extended: laravel::Result<()> = db::transaction(async |_| {
        db::query!(
            "INSERT INTO chamber_plan_intervals(revision_id, plan_version_id, starts_on, ends_on)
            SELECT id, {s.version}, DATE '2025-01-01', DATE '2026-01-01' FROM chamber_plan_revisions"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await;
    assert!(extended.is_err());
    let work_changed: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE work_requests SET chamber_plan_revision_id = NULL")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(work_changed.is_err());
    app.assert_database_count("work_requests", 1).await;
    app.assert_database_count("chamber_plan_intervals", 1).await;
    Ok(())
}

#[laravel::test]
async fn incomplete_calendars_and_overlapping_intervals_are_rejected_by_postgres(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    for seal in [false, true] {
        let command = str::uuid();
        let incomplete: laravel::Result<()> = db::transaction(async |_| {
            let id = db::query!(
                "INSERT INTO chamber_plan_revisions(chamber_id, revision, command_id, command_payload, actor_id,
                recorded_at, reason, calendar_policy, timezone, origin_day, interval_count)
                VALUES ({s.chamber}, 1, {command}, '{{}}'::jsonb, {s.actor}, CURRENT_TIMESTAMP, 'Incomplete',
                    'production-days-v1', 'Europe/Madrid', 1, 2) RETURNING id"
            )
            .insert_returning_id()
            .await?
            .unwrap();
            if seal {
                db::query!("UPDATE chamber_plan_revisions SET sealed_at = CURRENT_TIMESTAMP WHERE id = {id}")
                    .update()
                    .await?;
            }
            db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
            Ok(())
        })
        .await;
        assert!(incomplete.is_err());
    }
    let overlapping: laravel::Result<()> = db::transaction(async |_| {
        let command = str::uuid();
        let id = db::query!(
            "INSERT INTO chamber_plan_revisions(chamber_id, revision, command_id, command_payload, actor_id,
            recorded_at, reason, calendar_policy, timezone, origin_day, interval_count)
            VALUES ({s.chamber}, 1, {command}, '{{}}'::jsonb, {s.actor}, CURRENT_TIMESTAMP, 'Overlap',
                'production-days-v1', 'Europe/Madrid', 1, 2) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .unwrap();
        db::query!(
            "INSERT INTO chamber_plan_intervals(revision_id, plan_version_id, starts_on)
            VALUES ({id}, {s.version}, DATE '2026-01-01'), ({id}, {s.version}, DATE '2026-02-01')"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await;
    assert!(overlapping.is_err());
    app.assert_database_count("chamber_plan_revisions", 0).await;
    app.assert_database_count("work_requests", 0).await;
    Ok(())
}
