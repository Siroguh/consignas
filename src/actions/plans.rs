use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::Plan;

#[derive(Clone, Serialize)]
pub struct Registration {
    pub command_id: Uuid,
    pub code: String,
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Serialize)]
pub struct Publication {
    pub command_id: Uuid,
    pub expected_revision: i32,
    pub title: String,
    pub reason: String,
    pub steps: Vec<Step>,
}

#[laravel::input]
#[derive(Clone, Serialize)]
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
#[derive(Clone, Serialize)]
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
    register_owned(actor, input, None).await
}

async fn register_owned(actor: i64, input: &Registration, chamber: Option<i64>) -> laravel::Result<Plan> {
    if input.code.trim().is_empty()
        || input.code.len() > 100
        || input.name.trim().is_empty()
        || input.name.len() > 255
        || input.reason.trim().is_empty()
        || input.reason.len() > 4096
    {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id": actor, "input": input, "chamber_id": chamber});
    let now = laravel::now();
    db::transaction(async |_| {
        let id = db::query!(
            "INSERT INTO plans(code, name, created_at, actor_id, reason, command_id, command_payload, chamber_id)
             VALUES ({input.code}, {input.name}, {now}, {actor}, {input.reason}, {input.command_id}, {payload}, {chamber})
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
    publish_checked(plan, actor, input, None).await
}

pub async fn publish_checked(
    plan: i64,
    actor: i64,
    input: &Publication,
    expected_edit_revision: Option<i32>,
) -> laravel::Result<i64> {
    validate(input)?;
    if expected_edit_revision.is_some_and(|revision| revision < 0) {
        return Err(laravel::abort(422));
    }
    let mut payload = json!({"actor_id": actor, "publication": input});
    if let Some(revision) = expected_edit_revision {
        payload["expected_edit_revision"] = json!(revision);
    }
    db::transaction(async |_| {
        let chamber = lock_chamber(plan).await?;
        let archived = db::query!("SELECT archived_at IS NOT NULL FROM plans WHERE id = {plan} FOR UPDATE")
            .scalar::<bool>()
            .await?
            .or_abort(404)?;
        if let Some(stored) = db::query!(
            "SELECT id, command_payload FROM plan_versions WHERE plan_id = {plan} AND command_id = {input.command_id}"
        )
        .select_one_as::<StoredCommand>()
        .await?
        {
            if stored.command_payload != payload {
                return Err(laravel::abort(409));
            }
            return Ok(stored.id);
        }
        if archived {
            return Err(laravel::abort(409));
        }
        let previous =
            db::query!("SELECT id, revision, edit_revision FROM plan_versions WHERE plan_id = {plan} ORDER BY revision DESC LIMIT 1")
                .select_one_as::<Previous>()
                .await?;
        if previous.as_ref().map_or(0, |row| row.revision) != input.expected_revision
            || previous.as_ref().map_or(0, |row| row.edit_revision) != expected_edit_revision.unwrap_or(0) {
            return Err(laravel::abort(409));
        }
        let previous_id = previous.map(|row| row.id);
        let revision = input.expected_revision + 1;
        let step_count = input.steps.len() as i32;
        let now = Timestamp::from_microsecond(laravel::now().timestamp().as_microsecond())?;
        let id = db::query!(
            "INSERT INTO plan_versions(plan_id, revision, previous_id, command_id, command_payload,
                actor_id, recorded_at, reason, title, temperature_unit, humidity_unit, step_count)
             VALUES ({plan}, {revision}, {previous_id}, {input.command_id}, {payload}, {actor}, {now},
                {input.reason}, {input.title}, '°C', '%', {step_count}) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .or_abort(500)?;
        insert_steps(id, &input.steps).await?;
        db::query!("UPDATE plan_versions SET published_at = {now} WHERE id = {id}")
            .update()
            .await?;
        if let Some(chamber) = chamber {
            super::chamber_plans::activate(chamber, id, actor, input.command_id, &input.reason, now).await?;
        }
        Ok(id)
    })
    .await
}

async fn insert_steps(id: i64, steps: &[Step]) -> laravel::Result<()> {
    for (index, step) in steps.iter().enumerate() {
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
            )
            .insert()
            .await?;
        }
    }
    Ok(())
}

pub async fn snapshot(plan: i64, id: i64) -> laravel::Result<Value> {
    db::query!(
        "SELECT jsonb_build_object('id', v.id, 'plan_id', v.plan_id, 'revision', v.revision,
            'previous_id', v.previous_id, 'command_id', v.command_id, 'actor_id', v.actor_id,
            'recorded_at', v.recorded_at, 'published_at', v.published_at, 'reason', v.reason, 'title', v.title,
            'temperature_unit', v.temperature_unit, 'humidity_unit', v.humidity_unit,
            'edit_revision', v.edit_revision, 'used_at', v.used_at, 'editable',
                 v.published_at IS NULL AND p.archived_at IS NULL
                AND NOT EXISTS(SELECT 1 FROM plan_versions newer WHERE newer.plan_id=v.plan_id AND newer.revision>v.revision)
                AND NOT EXISTS(SELECT 1 FROM chamber_plan_intervals i JOIN chamber_plan_revisions r ON r.id=i.revision_id
                    WHERE i.plan_version_id=v.id AND p.chamber_id IS DISTINCT FROM r.chamber_id),
            'steps', (SELECT jsonb_agg(jsonb_build_object('id', s.id, 'position', s.position, 'name', s.name,
                'duration_days', s.duration_days, 'end_condition', s.end_condition,
                'temperature_min', s.temperature_min::text, 'temperature_max', s.temperature_max::text,
                'humidity_min', s.humidity_min::text, 'humidity_max', s.humidity_max::text,
                'rules', (SELECT jsonb_agg(jsonb_build_object('id', r.id, 'position', r.position, 'metric', r.metric,
                    'mode', r.mode, 'permitted_below', r.permitted_below::text, 'permitted_above', r.permitted_above::text,
                    'duration_hours', r.duration_hours::text, 'window_hours', r.window_hours::text) ORDER BY r.position)
                    FROM plan_deviation_rules r WHERE r.step_id = s.id)) ORDER BY s.position)
                FROM plan_steps s WHERE s.version_id = v.id))
         FROM plan_versions v JOIN plans p ON p.id=v.plan_id
         WHERE v.id = {id} AND v.plan_id = {plan} AND v.published_at IS NOT NULL"
    ).scalar::<Value>().await?.or_abort(404)
}

pub async fn lock_chamber(plan: i64) -> laravel::Result<Option<i64>> {
    let chamber = db::query!("SELECT chamber_id FROM plans WHERE id={plan}")
        .scalar::<Option<i64>>()
        .await?
        .or_abort(404)?;
    if let Some(chamber) = chamber {
        super::chamber_control::lock(chamber).await?;
    }
    Ok(chamber)
}

pub fn steps_from_snapshot(value: &Value) -> laravel::Result<Vec<Step>> {
    let mut steps = value["steps"].clone();
    for step in steps.as_array_mut().or_abort(500)? {
        let object = step.as_object_mut().or_abort(500)?;
        for key in ["id", "position", "end_condition"] {
            object.remove(key);
        }
        for rule in object["rules"].as_array_mut().or_abort(500)? {
            let rule = rule.as_object_mut().or_abort(500)?;
            for key in ["id", "position"] {
                rule.remove(key);
            }
        }
    }
    Ok(serde_json::from_value(steps)?)
}

pub async fn copy_to_chamber(
    chamber: i64,
    source: i64,
    actor: i64,
    command: Uuid,
    reason: &str,
) -> laravel::Result<Value> {
    let payload = json!({"actor_id":actor,"source_plan_id":source,"chamber_id":chamber,"reason":reason});
    create_owned(chamber, actor, command, reason, &payload, Some(source), None).await
}

pub async fn create_for_chamber(chamber: i64, actor: i64, input: &Publication) -> laravel::Result<Value> {
    validate(input)?;
    if input.expected_revision != 0 {
        return Err(laravel::abort(422));
    }
    let payload = json!({"actor_id":actor,"chamber_id":chamber,"publication":input});
    create_owned(
        chamber,
        actor,
        input.command_id,
        &input.reason,
        &payload,
        None,
        Some(input),
    )
    .await
}

async fn create_owned(
    chamber: i64,
    actor: i64,
    command: Uuid,
    reason: &str,
    payload: &Value,
    source: Option<i64>,
    definition: Option<&Publication>,
) -> laravel::Result<Value> {
    db::transaction(async |_| {
        super::chamber_control::lock(chamber).await?;
        if let Some(stored)=db::query!("SELECT e.command_payload,e.receipt FROM plan_edits e JOIN plans p ON p.id=e.plan_id WHERE p.chamber_id={chamber} AND e.command_id={command}").select_one_as::<EditReceipt>().await? {
            if &stored.command_payload!=payload { return Err(laravel::abort(409)); }
            return Ok(stored.receipt);
        }
        let room = crate::models::Chamber::find_or_fail(chamber).await?;
        if room.kind != "chamber" || room.archived_at.is_some() { invalid!(chamber => "Choose an active production chamber."); }
        if db::query!("SELECT EXISTS(SELECT 1 FROM plans WHERE chamber_id={chamber})").scalar::<bool>().await?.unwrap_or(false) {
            return Err(laravel::abort(409));
        }
        let publication = if let Some(source) = source {
            let source_version = db::query!("SELECT v.id FROM plan_versions v JOIN plans p ON p.id=v.plan_id
                WHERE v.plan_id={source} AND v.published_at IS NOT NULL AND p.archived_at IS NULL ORDER BY v.revision DESC LIMIT 1")
                .scalar::<i64>().await?.or_abort(422)?;
            let snapshot = snapshot(source, source_version).await?;
            Publication { command_id: command, expected_revision: 0, title: "Versión 1".into(),
                reason: reason.into(), steps: steps_from_snapshot(&snapshot)? }
        } else {
            definition.cloned().or_abort(422)?
        };
        let plan = register_owned(actor, &Registration { command_id: command, code: format!("chamber:{chamber}"), name: room.name, reason: reason.into() }, Some(chamber)).await?;
        let version = publish(plan.id, actor, &publication).await?;
        let receipt=snapshot(plan.id, version).await?;
        let now=laravel::now();
        db::query!("INSERT INTO plan_edits(plan_id,version_id,command_id,command_payload,actor_id,recorded_at,reason,before_content,receipt)
            VALUES({plan.id},{version},{command},{payload},{actor},{now},{reason},'null'::jsonb,{receipt})").insert().await?;
        Ok(receipt)
    }).await
}

pub async fn edit(
    plan: i64,
    revision: i32,
    actor: i64,
    expected_edit: i32,
    input: &Publication,
    replace_used: bool,
) -> laravel::Result<Value> {
    edit_checked(plan, revision, actor, expected_edit, input, replace_used, None).await
}

pub async fn edit_checked(
    plan: i64,
    revision: i32,
    actor: i64,
    expected_edit: i32,
    input: &Publication,
    replace_used: bool,
    expected_editable: Option<bool>,
) -> laravel::Result<Value> {
    validate(input)?;
    let mut payload = json!({"actor_id":actor,"revision":revision,"expected_edit_revision":expected_edit,"input":input,"replace_used":replace_used});
    if let Some(editable) = expected_editable {
        payload["expected_editable"] = json!(editable);
    }
    db::transaction(async |_| {
        lock_chamber(plan).await?;
        let archived = db::query!("SELECT archived_at IS NOT NULL FROM plans WHERE id={plan} FOR UPDATE").scalar::<bool>().await?.or_abort(404)?;
        if let Some(stored) = db::query!("SELECT command_payload,receipt FROM plan_edits WHERE plan_id={plan} AND command_id={input.command_id}").select_one_as::<EditReceipt>().await? {
            if stored.command_payload != payload { return Err(laravel::abort(409)); }
            return Ok(stored.receipt);
        }
        let version = db::query!("SELECT id FROM plan_versions WHERE plan_id={plan} AND revision={revision} AND published_at IS NOT NULL FOR UPDATE").scalar::<i64>().await?.or_abort(404)?;
        let before = snapshot(plan, version).await?;
        let current = db::query!("SELECT max(revision) FROM plan_versions WHERE plan_id={plan}").scalar::<i32>().await?.or_abort(404)?;
        if archived || before["edit_revision"].as_i64() != Some(i64::from(expected_edit)) || input.expected_revision != current || revision != current
            || expected_editable.is_some_and(|editable| before["editable"].as_bool() != Some(editable)) {
            return Err(laravel::abort(409));
        }
        let version = if before["editable"] != true {
            if !replace_used { return Err(laravel::abort(409)); }
            publish_checked(plan, actor, input, Some(expected_edit)).await?
        } else {
            db::query!("UPDATE plan_versions SET editing=true WHERE id={version}").update().await?;
            db::query!("DELETE FROM plan_deviation_rules WHERE version_id={version}").delete().await?;
            db::query!("DELETE FROM plan_steps WHERE version_id={version}").delete().await?;
            insert_steps(version, &input.steps).await?;
            let count = input.steps.len() as i32;
            db::query!("UPDATE plan_versions SET title={input.title},reason={input.reason},step_count={count},edit_revision=edit_revision+1,editing=false WHERE id={version}").update().await?;
            version
        };
        let receipt = snapshot(plan,version).await?;
        let now=laravel::now();
        db::query!("INSERT INTO plan_edits(plan_id,version_id,command_id,command_payload,actor_id,recorded_at,reason,before_content,receipt)
            VALUES({plan},{version},{input.command_id},{payload},{actor},{now},{input.reason},{before},{receipt})").insert().await?;
        Ok(receipt)
    }).await
}

#[derive(db::FromRow)]
struct EditReceipt {
    #[db(json)]
    command_payload: Value,
    #[db(json)]
    receipt: Value,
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
    edit_revision: i32,
}

#[derive(db::FromRow)]
struct StoredCommand {
    id: i64,
    #[db(json)]
    command_payload: Value,
}
