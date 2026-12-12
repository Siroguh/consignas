use laravel::{db, str};

pub async fn set(chamber: i64, actor: i64, version: Option<i64>) -> laravel::Result<i64> {
    starting(chamber, actor, version, "2026-01-01").await
}

pub async fn starting(chamber: i64, actor: i64, version: Option<i64>, day: &str) -> laravel::Result<i64> {
    let key = str::uuid();
    let count = i32::from(version.is_some());
    let now = laravel::now();
    let id=db::query!("INSERT INTO chamber_plan_revisions(chamber_id,revision,previous_id,command_id,command_payload,actor_id,recorded_at,reason,calendar_policy,timezone,origin_day,interval_count)
        SELECT {chamber},count(*)+1,max(id),{key},'{{}}'::jsonb,{actor},{now},'Test plan','production-days-v1','Europe/Madrid',1,{count}
        FROM chamber_plan_revisions WHERE chamber_id={chamber} RETURNING id").insert_returning_id().await?.unwrap();
    if let Some(version) = version {
        db::query!("INSERT INTO chamber_plan_intervals(revision_id,plan_version_id,starts_on) VALUES ({id},{version},{day}::date)").insert().await?;
    }
    db::query!("UPDATE chamber_plan_revisions SET sealed_at={now} WHERE id={id}")
        .update()
        .await?;
    Ok(id)
}
