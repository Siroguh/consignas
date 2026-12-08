use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::Plan;

#[derive(Serialize)]
pub struct Registration {
    pub command_id: Uuid,
    pub code: String,
    pub name: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Publication {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub title: String,
    pub reason: String,
    pub steps: Vec<Step>,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(min_value(1))]
    pub duration_days: Option<i32>,
    pub temperature_min: String,
    pub temperature_max: String,
    pub humidity_min: String,
    pub humidity_max: String,
    #[validate(min_items(2), max_items(100))]
    #[serde(default = "default_rules")]
    pub rules: Vec<DeviationRule>,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeviationRule {
    #[validate(one_of("temperature", "humidity"))]
    pub metric: String,
    #[validate(one_of("continuous", "cumulative"))]
    pub mode: String,
    pub permitted_below: String,
    pub permitted_above: String,
    #[serde(default = "default_duration")]
    pub duration_hours: String,
    pub window_hours: Option<String>,
}

fn default_duration() -> String {
    super::sensor_deviations::DEFAULT_DURATION_HOURS.into()
}

fn default_rules() -> Vec<DeviationRule> {
    ["temperature", "humidity"]
        .into_iter()
        .map(|metric| DeviationRule {
            metric: metric.into(),
            mode: "continuous".into(),
            permitted_below: "0".into(),
            permitted_above: "0".into(),
            duration_hours: default_duration(),
            window_hours: None,
        })
        .collect()
}

pub async fn register(actor: i64, input: &Registration) -> laravel::Result<Plan> {
    if input.code.trim().is_empty()
        || input.code.len() > 100
        || input.name.trim().is_empty()
        || input.name.len() > 255
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
    {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id": actor, "input": input});
    let now = laravel::now();
    db::transaction(async |_| {
        let id = db::query!(
            "INSERT INTO plans(code, name, created_at, actor_id, reason, command_id, command_payload)
             VALUES ({input.code}, {input.name}, {now}, {actor}, {input.reason}, {input.command_id}, {payload})
             ON CONFLICT DO NOTHING RETURNING id"
        )
        .insert_returning_id()
        .await?;
        if let Some(id) = id {
            return Plan::find_or_fail(id).await;
        }
        let plan = Plan::query()
            .filter(Plan::command_id.eq(input.command_id))
            .first()
            .await?
            .or_abort(409)?;
        if plan.command_payload != payload {
            return Err(laravel::abort(409));
        }
        Ok(plan)
    })
    .await
}

pub async fn publish(plan: i64, actor: i64, input: &Publication) -> laravel::Result<i64> {
    validate(input)?;
    let payload = json!({"actor_id": actor, "publication": input});
    db::transaction(async |_| {
        let archived = db::query!("SELECT archived_at IS NOT NULL FROM plans WHERE id = {plan} FOR UPDATE")
            .scalar::<bool>().await?.or_abort(404)?;
        if let Some(stored) = db::query!(
            "SELECT id, command_payload FROM plan_versions WHERE plan_id = {plan} AND command_id = {input.command_id}"
        ).select_one_as::<StoredCommand>().await? {
            if stored.command_payload != payload {
                return Err(laravel::abort(409));
            }
            return Ok(stored.id);
        }
        if archived {
            return Err(laravel::abort(409));
        }
        let previous = db::query!("SELECT id, revision FROM plan_versions WHERE plan_id = {plan} ORDER BY revision DESC LIMIT 1")
            .select_one_as::<Previous>().await?;
        if previous.as_ref().map_or(0, |row| row.revision) != input.expected_revision {
            return Err(laravel::abort(409));
        }
        let previous_id = previous.map(|row| row.id);
        let revision = input.expected_revision + 1;
        let step_count = input.steps.len() as i32;
        let now = laravel::now();
        let id = db::query!(
            "INSERT INTO plan_versions(plan_id, revision, previous_id, command_id, command_payload,
                actor_id, recorded_at, reason, title, temperature_unit, humidity_unit, step_count)
             VALUES ({plan}, {revision}, {previous_id}, {input.command_id}, {payload}, {actor}, {now},
                {input.reason}, {input.title}, '°C', '%', {step_count}) RETURNING id"
        ).insert_returning_id().await?.or_abort(500)?;
        for (index, step) in input.steps.iter().enumerate() {
            let position = (index + 1) as i32;
            let rule_count = step.rules.len() as i32;
            let step_id = db::query!(
                "INSERT INTO plan_steps(version_id, position, name, duration_days, temperature_min, temperature_max,
                    humidity_min, humidity_max, rule_count)
                 VALUES ({id}, {position}, {step.name}, {step.duration_days}, {step.temperature_min}::numeric,
                    {step.temperature_max}::numeric, {step.humidity_min}::numeric, {step.humidity_max}::numeric, {rule_count}) RETURNING id"
            ).insert_returning_id().await?.or_abort(500)?;
            for (index, rule) in step.rules.iter().enumerate() {
                let position = (index + 1) as i32;
                db::query!(
                    "INSERT INTO plan_deviation_rules(version_id, step_id, position, metric, mode,
                        permitted_below, permitted_above, duration_hours, window_hours)
                     VALUES ({id}, {step_id}, {position}, {rule.metric}, {rule.mode}, {rule.permitted_below}::numeric,
                        {rule.permitted_above}::numeric, {rule.duration_hours}::numeric, {rule.window_hours}::numeric)"
                ).insert().await?;
            }
        }
        db::query!("UPDATE plan_versions SET published_at = {now} WHERE id = {id}").update().await?;
        Ok(id)
    }).await
}

pub async fn snapshot(plan: i64, id: i64) -> laravel::Result<Value> {
    db::query!(
        "SELECT jsonb_build_object('id', v.id, 'plan_id', v.plan_id, 'revision', v.revision,
            'previous_id', v.previous_id, 'command_id', v.command_id, 'actor_id', v.actor_id,
            'recorded_at', v.recorded_at, 'published_at', v.published_at, 'reason', v.reason, 'title', v.title,
            'temperature_unit', v.temperature_unit, 'humidity_unit', v.humidity_unit,
            'steps', (SELECT jsonb_agg(jsonb_build_object('id', s.id, 'position', s.position, 'name', s.name,
                'duration_days', s.duration_days, 'end_condition', s.end_condition,
                'temperature_min', s.temperature_min::text, 'temperature_max', s.temperature_max::text,
                'humidity_min', s.humidity_min::text, 'humidity_max', s.humidity_max::text,
                'rules', (SELECT jsonb_agg(jsonb_build_object('id', r.id, 'position', r.position, 'metric', r.metric,
                    'mode', r.mode, 'permitted_below', r.permitted_below::text, 'permitted_above', r.permitted_above::text,
                    'duration_hours', r.duration_hours::text, 'window_hours', r.window_hours::text) ORDER BY r.position)
                    FROM plan_deviation_rules r WHERE r.step_id = s.id)) ORDER BY s.position)
                FROM plan_steps s WHERE s.version_id = v.id))
         FROM plan_versions v WHERE v.id = {id} AND v.plan_id = {plan} AND v.published_at IS NOT NULL"
    ).scalar::<Value>().await?.or_abort(404)
}

fn validate(input: &Publication) -> laravel::Result<()> {
    if !(0..i32::MAX).contains(&input.expected_revision)
        || input.title.trim().is_empty()
        || input.title.len() > 255
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
        || !(1..=1000).contains(&input.steps.len())
    {
        return Err(laravel::abort(422));
    }
    for (index, step) in input.steps.iter().enumerate() {
        let path = format!("steps.{index}");
        if step.name.trim().is_empty() || step.name.len() > 255 {
            invalid!(format!("{path}.name") => "An unambiguous stage name is required.");
        }
        if (index + 1 == input.steps.len()) != step.duration_days.is_none()
            || step.duration_days.is_some_and(|days| days <= 0)
        {
            invalid!(format!("{path}.duration_days") => "Only the final stage has no duration: it ends when the lot is finished.");
        }
        let temperature_min = decimal(&step.temperature_min, &format!("{path}.temperature_min"))?;
        let temperature_max = decimal(&step.temperature_max, &format!("{path}.temperature_max"))?;
        let humidity_min = decimal(&step.humidity_min, &format!("{path}.humidity_min"))?;
        let humidity_max = decimal(&step.humidity_max, &format!("{path}.humidity_max"))?;
        if temperature_min > temperature_max {
            invalid!(format!("{path}.temperature_max") => "Maximum must be at least minimum.");
        }
        if humidity_min < Decimal::from(0) || humidity_min > Decimal::from(100) {
            invalid!(format!("{path}.humidity_min") => "Humidity must be between 0 and 100 percent.");
        }
        if humidity_max < humidity_min || humidity_max > Decimal::from(100) {
            invalid!(format!("{path}.humidity_max") => "Maximum humidity must be at least minimum and at most 100 percent.");
        }
        if !(2..=100).contains(&step.rules.len())
            || !step.rules.iter().any(|r| r.metric == "temperature")
            || !step.rules.iter().any(|r| r.metric == "humidity")
        {
            invalid!(format!("{path}.rules") => "Each stage needs deviation rules for both temperature and humidity (2–100 rules).");
        }
        for (index, rule) in step.rules.iter().enumerate() {
            validate_rule(rule, &format!("{path}.rules.{index}"))?;
        }
    }
    Ok(())
}

fn validate_rule(rule: &DeviationRule, path: &str) -> laravel::Result<()> {
    if !matches!(rule.metric.as_str(), "temperature" | "humidity") {
        invalid!(format!("{path}.metric") => "Choose temperature or humidity.");
    }
    for (field, value) in [
        ("permitted_below", &rule.permitted_below),
        ("permitted_above", &rule.permitted_above),
    ] {
        if decimal(value, &format!("{path}.{field}"))? < Decimal::from(0) {
            invalid!(format!("{path}.{field}") => "Permitted deviation cannot be negative.");
        }
    }
    let duration = decimal(&rule.duration_hours, &format!("{path}.duration_hours"))?;
    validate_hours(&duration, &format!("{path}.duration_hours"))?;
    match (rule.mode.as_str(), &rule.window_hours) {
        ("continuous", None) => {}
        ("cumulative", Some(window)) if decimal(window, &format!("{path}.window_hours"))? >= duration => {
            validate_hours(
                &decimal(window, &format!("{path}.window_hours"))?,
                &format!("{path}.window_hours"),
            )?;
        }
        _ => {
            invalid!(format!("{path}.window_hours") => "Continuous rules have no window; cumulative rules require a window at least as long as their duration.")
        }
    }
    Ok(())
}

fn validate_hours(hours: &Decimal, field: &str) -> laravel::Result<()> {
    let micros = hours * Decimal::from(3_600_000_000_i64);
    if !micros.is_integer() || micros.to_i64().is_none_or(|value| value <= 0) {
        invalid!(field.to_owned() => "Use a positive duration representable in whole microseconds.");
    }
    Ok(())
}

fn decimal(value: &str, field: &str) -> laravel::Result<Decimal> {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let mut parts = unsigned.split('.');
    let integer = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if value.len() > 80
        || integer.is_empty()
        || !integer.bytes().all(|b| b.is_ascii_digit())
        || fraction.is_some_and(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
        || parts.next().is_some()
    {
        invalid!(field.to_owned() => "Use a decimal string of at most 80 characters without exponent notation.");
    }
    value.parse().map_err(|_| laravel::abort(422))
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
