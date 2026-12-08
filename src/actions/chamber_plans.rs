use laravel::db;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize)]
pub struct Revision {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub reason: String,
    pub intervals: Vec<Interval>,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    #[validate(min_value(1))]
    pub plan_version_id: i64,
    pub starts_on: Date,
    pub ends_on: Option<Date>,
}

pub async fn publish(chamber: i64, actor: i64, input: &Revision) -> laravel::Result<i64> {
    validate(input)?;
    let payload = json!({"actor_id": actor, "revision": input});
    db::transaction(async |_| {
        let kind = db::query!("SELECT kind FROM chambers WHERE id = {chamber} FOR NO KEY UPDATE")
            .scalar::<String>().await?.or_abort(404)?;
        if kind == "terminal" {
            invalid!(chamber => "A terminal destination cannot apply a chamber plan.");
        }
        if let Some(stored) = db::query!(
            "SELECT id, command_payload FROM chamber_plan_revisions
             WHERE chamber_id = {chamber} AND command_id = {input.command_id} AND sealed_at IS NOT NULL"
        ).select_one_as::<StoredCommand>().await? {
            if stored.command_payload != payload {
                return Err(laravel::abort(409));
            }
            return Ok(stored.id);
        }
        let previous = db::query!(
            "SELECT id, revision FROM chamber_plan_revisions WHERE chamber_id = {chamber} AND sealed_at IS NOT NULL
             ORDER BY revision DESC LIMIT 1"
        ).select_one_as::<Previous>().await?;
        if previous.as_ref().map_or(0, |row| row.revision) != input.expected_revision {
            return Err(laravel::abort(409));
        }
        let versions: Vec<_> = input.intervals.iter().map(|interval| interval.plan_version_id).collect();
        let unavailable = db::query!(
            "SELECT EXISTS (SELECT 1 FROM jsonb_array_elements_text({versions}::jsonb) i(id)
             LEFT JOIN plan_versions v ON v.id = i.id::bigint WHERE v.id IS NULL OR v.published_at IS NULL)"
        ).scalar::<bool>().await?.unwrap_or(true);
        if unavailable {
            invalid!(intervals => "All intervals must reference an existing published plan version.");
        }
        let previous_id = previous.map(|row| row.id);
        let revision = input.expected_revision + 1;
        let count = input.intervals.len() as i32;
        let now = laravel::now();
        let id = db::query!(
            "INSERT INTO chamber_plan_revisions(chamber_id, revision, previous_id, command_id, command_payload,
                actor_id, recorded_at, reason, calendar_policy, timezone, origin_day, interval_count)
             VALUES ({chamber}, {revision}, {previous_id}, {input.command_id}, {payload}, {actor}, {now}, {input.reason},
                'production-days-v1', 'Europe/Madrid', 1, {count}) RETURNING id"
        ).insert_returning_id().await?.or_abort(500)?;
        let intervals = serde_json::to_value(&input.intervals)?;
        db::query!(
            "INSERT INTO chamber_plan_intervals(revision_id, plan_version_id, starts_on, ends_on)
             SELECT {id}, i.plan_version_id, i.starts_on, i.ends_on FROM jsonb_to_recordset({intervals}::jsonb)
                AS i(plan_version_id bigint, starts_on date, ends_on date) ORDER BY i.starts_on"
        ).insert().await?;
        db::query!("UPDATE chamber_plan_revisions SET sealed_at = {now} WHERE id = {id}").update().await?;
        let controlled = db::query!("SELECT EXISTS(SELECT 1 FROM chamber_controls WHERE chamber_id = {chamber})")
            .scalar::<bool>().await?.unwrap_or(false);
        if controlled {
            super::chamber_control::sync(chamber, super::production_commands::today()?, actor, "plan_calendar_changed", None).await?;
        }
        Ok(id)
    }).await
}

pub async fn snapshot(chamber: i64, revision: i32) -> laravel::Result<Value> {
    db::query!(
        "SELECT jsonb_build_object('id', r.id, 'chamber_id', r.chamber_id, 'revision', r.revision,
            'previous_id', r.previous_id, 'command_id', r.command_id, 'actor_id', r.actor_id,
            'recorded_at', r.recorded_at, 'reason', r.reason, 'sealed_at', r.sealed_at,
            'calendar_policy', r.calendar_policy, 'timezone', r.timezone, 'origin_day', r.origin_day,
            'intervals', COALESCE((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.starts_on)
                FROM chamber_plan_intervals i WHERE i.revision_id = r.id), '[]'::jsonb))
         FROM chamber_plan_revisions r WHERE r.chamber_id = {chamber} AND r.revision = {revision} AND r.sealed_at IS NOT NULL"
    ).scalar::<Value>().await?.or_abort(404)
}

#[derive(Debug, Deserialize, Serialize, db::FromRow)]
pub struct Assignment {
    pub revision_id: Option<i64>,
    pub revision: Option<i32>,
    pub interval_id: Option<i64>,
    pub plan_version_id: Option<i64>,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
    pub next_assignment_boundary: Option<Date>,
}

pub async fn resolve(chamber: i64, revision: Option<i32>, on: Date) -> laravel::Result<Assignment> {
    if on.year() < 1 {
        return Err(laravel::abort(400));
    }
    let result = db::query!(
        "SELECT r.id AS revision_id, r.revision, i.id AS interval_id, i.plan_version_id, i.starts_on, i.ends_on,
            (SELECT min(boundary) FROM (
                SELECT starts_on AS boundary FROM chamber_plan_intervals WHERE revision_id = r.id AND starts_on > {on}
                UNION ALL SELECT ends_on FROM chamber_plan_intervals WHERE revision_id = r.id AND ends_on > {on}
            ) boundaries) AS next_assignment_boundary
         FROM chambers c LEFT JOIN LATERAL (
            SELECT id, revision FROM chamber_plan_revisions WHERE chamber_id = c.id AND sealed_at IS NOT NULL
                AND ({revision}::integer IS NULL OR revision = {revision}) ORDER BY revision DESC LIMIT 1
         ) r ON true LEFT JOIN chamber_plan_intervals i ON i.revision_id = r.id
            AND i.starts_on <= {on} AND (i.ends_on IS NULL OR {on} < i.ends_on)
         WHERE c.id = {chamber}"
    )
    .select_one_as::<Assignment>()
    .await?
    .or_abort(404)?;
    if revision.is_some() && result.revision_id.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(result)
}

fn validate(input: &Revision) -> laravel::Result<()> {
    if !(0..i32::MAX).contains(&input.expected_revision)
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || input.intervals.len() > 1000
    {
        return Err(laravel::abort(422));
    }
    let mut sorted: Vec<_> = input.intervals.iter().enumerate().collect();
    sorted.sort_by_key(|(_, interval)| interval.starts_on);
    for (position, (index, interval)) in sorted.iter().enumerate() {
        if interval.plan_version_id <= 0 {
            invalid!(format!("intervals.{index}.plan_version_id") => "A published plan version is required.");
        }
        if interval.starts_on.year() < 1 {
            invalid!(format!("intervals.{index}.starts_on") => "Use a date between years 1 and 9999.");
        }
        if interval.ends_on.is_some_and(|end| end <= interval.starts_on) {
            invalid!(format!("intervals.{index}.ends_on") => "The end date must be after the start date.");
        }
        if position > 0
            && sorted[position - 1]
                .1
                .ends_on
                .is_none_or(|end| end > interval.starts_on)
        {
            invalid!(format!("intervals.{index}.starts_on") => "A chamber cannot have overlapping plan assignments.");
        }
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Previous {
    id: i64,
    revision: i32,
}

#[derive(db::FromRow)]
struct StoredCommand {
    id: i64,
    #[db(json)]
    command_payload: Value,
}
