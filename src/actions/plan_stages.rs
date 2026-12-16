use laravel::db;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;
use serde_json::Value;

pub const TIMEZONE: &str = "Europe/Madrid";
pub const CALENDAR_POLICY: &str = "production-days-v1";

#[derive(Debug, Serialize)]
pub struct Stage {
    pub age_day: i64,
    pub starts_on: Date,
    pub next_stage_on: Option<Date>,
    pub next_stage_at: Option<Timestamp>,
    pub definition: Value,
}

pub async fn apply(version: i64, created_on: Date, on: Date) -> laravel::Result<Stage> {
    let now = laravel::now();
    db::query!("UPDATE plan_versions SET used_at={now} WHERE id={version} AND used_at IS NULL")
        .update()
        .await?;
    resolve(version, created_on, on).await
}

pub async fn resolve(version: i64, created_on: Date, on: Date) -> laravel::Result<Stage> {
    if created_on.year() < 1 || on < created_on {
        return Err(laravel::abort(400));
    }
    let age = created_on.diff_in_days(&on) + 1;
    let step = db::query!(
        "WITH ordered AS (
            SELECT s.*, COALESCE(sum(duration_days) OVER (ORDER BY position ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING), 0)::bigint AS elapsed_days
            FROM plan_steps s JOIN plan_versions v ON v.id = s.version_id WHERE v.id = {version} AND v.published_at IS NOT NULL
         )
         SELECT elapsed_days, duration_days, jsonb_build_object('id', s.id, 'version_id', s.version_id, 'position', s.position,
            'name', s.name, 'duration_days', s.duration_days, 'end_condition', s.end_condition,
            'temperature_min', s.temperature_min::text, 'temperature_max', s.temperature_max::text,
            'humidity_min', s.humidity_min::text, 'humidity_max', s.humidity_max::text,
            'rules', (SELECT jsonb_agg(jsonb_build_object('id', r.id, 'position', r.position, 'metric', r.metric,
                'mode', r.mode, 'permitted_below', r.permitted_below::text, 'permitted_above', r.permitted_above::text,
                'duration_hours', r.duration_hours::text, 'window_hours', r.window_hours::text,'response',r.response) ORDER BY r.position)
                FROM plan_deviation_rules r WHERE r.step_id = s.id)) AS definition
         FROM ordered s WHERE {age} > elapsed_days AND (duration_days IS NULL OR {age} <= elapsed_days + duration_days)"
    ).select_one_as::<StageRow>().await?.or_abort(404)?;
    let starts_on = created_on
        .checked_add(step.elapsed_days.days())
        .map_err(|_| laravel::abort(422))?;
    let next_stage_on = step
        .duration_days
        .map(|days| starts_on.checked_add(i64::from(days).days()))
        .transpose()
        .map_err(|_| laravel::abort(422))?;
    let next_stage_at = next_stage_on.map(midnight).transpose()?;
    Ok(Stage {
        age_day: age,
        starts_on,
        next_stage_on,
        next_stage_at,
        definition: step.definition,
    })
}

pub fn midnight(on: Date) -> laravel::Result<Timestamp> {
    Ok(on.at(0, 0, 0, 0).in_tz(TIMEZONE)?.timestamp())
}

#[derive(db::FromRow)]
struct StageRow {
    elapsed_days: i64,
    duration_days: Option<i32>,
    #[db(json)]
    definition: Value,
}
