use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil::Date};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::lot_intakes::INITIAL_CHAMBER_CODE;

pub async fn activate(
    chamber: i64,
    version: i64,
    actor: i64,
    command: Uuid,
    reason: &str,
    now: Timestamp,
) -> laravel::Result<()> {
    let on = now.in_tz(super::plan_stages::TIMEZONE)?.date();
    let previous = db::query!("SELECT id,revision FROM chamber_plan_revisions WHERE chamber_id={chamber} AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1").select_one_as::<Previous>().await?;
    let revision = previous.as_ref().map_or(1, |p| p.revision + 1);
    let previous_id = previous.map(|p| p.id);
    let count = db::query!(
        "SELECT count(*)::integer+1 FROM chamber_plan_intervals WHERE revision_id={previous_id} AND starts_at<{now}"
    )
    .scalar::<i32>()
    .await?
    .unwrap_or(1);
    let payload = json!({"version_id":version,"effective_at":now,"reason":reason});
    let id = db::query!("INSERT INTO chamber_plan_revisions(chamber_id,revision,previous_id,command_id,command_payload,actor_id,recorded_at,reason,calendar_policy,timezone,origin_day,interval_count)
        VALUES({chamber},{revision},{previous_id},{command},{payload},{actor},{now},{reason},'production-days-v1','Europe/Madrid',1,{count}) RETURNING id").insert_returning_id().await?.or_abort(500)?;
    db::query!("INSERT INTO chamber_plan_intervals(revision_id,plan_version_id,starts_on,ends_on,starts_at,ends_at)
        SELECT {id},plan_version_id,starts_on,CASE WHEN ends_at IS NULL OR ends_at>{now} THEN {on} ELSE ends_on END,
            starts_at,LEAST(COALESCE(ends_at,{now}),{now}) FROM chamber_plan_intervals WHERE revision_id={previous_id} AND starts_at<{now}").insert().await?;
    db::query!("INSERT INTO chamber_plan_intervals(revision_id,plan_version_id,starts_on,starts_at) VALUES({id},{version},{on},{now})").insert().await?;
    db::query!("UPDATE chamber_plan_revisions SET sealed_at={now} WHERE id={id}")
        .update()
        .await?;
    super::chamber_control::sync(chamber, on, actor, "plan_version_published", None).await?;
    Ok(())
}

#[derive(Debug, Deserialize, Serialize, db::FromRow)]
pub struct Assignment {
    pub fixed: bool,
    pub revision_id: Option<i64>,
    pub revision: Option<i32>,
    pub interval_id: Option<i64>,
    pub plan_version_id: Option<i64>,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
    pub next_assignment_boundary: Option<Date>,
    pub starts_at: Option<Timestamp>,
    pub ends_at: Option<Timestamp>,
    pub next_assignment_at: Option<Timestamp>,
}

impl Assignment {
    pub async fn stage(&self, version: i64, created_on: Date, on: Date) -> laravel::Result<super::plan_stages::Stage> {
        // Salting follows the first step for the entire stay, without changing the lot's age.
        if !self.fixed {
            return super::plan_stages::apply(version, created_on, on).await;
        }
        let mut stage = super::plan_stages::apply(version, created_on, created_on).await?;
        // Older versions supply the alert rules, but their limits may predate fixed salting.
        for (key, value) in super::chamber_control::salting_limits().as_object().or_abort(500)? {
            stage.definition[key] = value.clone();
        }
        stage.age_day = created_on.diff_in_days(&on) + 1;
        stage.next_stage_on = None;
        stage.next_stage_at = None;
        Ok(stage)
    }
}

pub fn instant(on: Date) -> laravel::Result<Timestamp> {
    if on.year() < 1 {
        return Err(laravel::abort(400));
    }
    let now = laravel::now().timestamp();
    if now.in_tz(super::plan_stages::TIMEZONE)?.date() == on {
        Ok(now)
    } else {
        super::plan_stages::midnight(on)
    }
}

pub async fn resolve_at(chamber: i64, at: Timestamp) -> laravel::Result<Assignment> {
    let result = db::query!(
        "SELECT c.code={INITIAL_CHAMBER_CODE} AS fixed, r.id AS revision_id, r.revision, i.id AS interval_id, i.plan_version_id, i.starts_on, i.ends_on,
            i.starts_at,i.ends_at,
            (SELECT min(boundary) FROM (
                SELECT starts_at AS boundary FROM chamber_plan_intervals WHERE revision_id=r.id AND starts_at>{at}
                UNION ALL SELECT ends_at FROM chamber_plan_intervals WHERE revision_id=r.id AND ends_at>{at}
            ) boundaries) AS next_assignment_at,
            (SELECT min(boundary) FROM (
                SELECT starts_on AS boundary FROM chamber_plan_intervals WHERE revision_id = r.id AND starts_at > {at}
                UNION ALL SELECT ends_on FROM chamber_plan_intervals WHERE revision_id = r.id AND ends_at > {at}
            ) boundaries) AS next_assignment_boundary
         FROM chambers c LEFT JOIN LATERAL (
            SELECT id, revision FROM chamber_plan_revisions WHERE chamber_id = c.id AND sealed_at IS NOT NULL
                ORDER BY revision DESC LIMIT 1
         ) r ON true LEFT JOIN chamber_plan_intervals i ON i.revision_id = r.id
             AND i.starts_at <= {at} AND (i.ends_at IS NULL OR {at} < i.ends_at)
         WHERE c.id = {chamber}"
    )
    .select_one_as::<Assignment>()
    .await?
    .or_abort(404)?;
    Ok(result)
}

#[derive(db::FromRow)]
struct Previous {
    id: i64,
    revision: i32,
}
