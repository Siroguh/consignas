use laravel::{db, numeric::Decimal, prelude::*, str::Uuid, time::Timestamp, validation::invalid};
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    conditions::{self, State},
    production_commands::decimal,
    sensor_coverage,
};

#[laravel::input]
#[derive(Clone, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    #[validate(one_of("warning", "error"))]
    pub severity: String,
    pub open_incident: bool,
    #[serde(default)]
    #[validate(min_value(0), max_value(525600))]
    pub recovery_minutes: i32,
    #[validate(max_length(255))]
    pub title: Option<String>,
}

impl Default for Response {
    fn default() -> Self {
        Self {
            severity: "error".into(),
            open_incident: true,
            recovery_minutes: 0,
            title: None,
        }
    }
}

impl Response {
    pub fn validate(&self) -> laravel::Result<()> {
        if !matches!(self.severity.as_str(), "warning" | "error")
            || !(0..=525600).contains(&self.recovery_minutes)
            || self
                .title
                .as_ref()
                .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 255)
        {
            invalid!(response=>"Indica gravedad, título no vacío y un plazo de recuperación válido.");
        }
        Ok(())
    }
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[validate(required, max_length(80))]
    pub key: String,
    #[validate(one_of("temperature", "humidity"))]
    pub metric: String,
    pub sensor_id: Option<i64>,
    pub condition: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    #[validate(min_value(1), max_value(525600))]
    pub duration_minutes: i32,
    #[validate(min_value(1), max_value(525600))]
    pub window_minutes: Option<i32>,
    pub response: Response,
}

pub fn catalogue() -> Value {
    json!({"conditions":[
        {"key":"above","limits":["maximum"]}, {"key":"below","limits":["minimum"]},
        {"key":"outside","limits":["minimum","maximum"]}, {"key":"missing","limits":[]}, {"key":"invalid","limits":[]}],
        "metrics":["temperature","humidity"],"severity":["warning","error"],"measurement_minutes":5,
        "max_duration_minutes":525600,"plan_condition":"plan_outside",
        "plan_rules":super::plans::default_rules(),"plan_response":Response::default()})
}

pub struct Predicate {
    condition: String,
    minimum: Option<Decimal>,
    maximum: Option<Decimal>,
}

impl Rule {
    pub fn predicate(&self) -> laravel::Result<Predicate> {
        let minimum = self.minimum.as_deref().map(|s| decimal(s, "minimum")).transpose()?;
        let maximum = self.maximum.as_deref().map(|s| decimal(s, "maximum")).transpose()?;
        let valid = match self.condition.as_str() {
            "above" => minimum.is_none() && maximum.is_some(),
            "below" => maximum.is_none() && minimum.is_some(),
            "outside" => minimum.is_some() && maximum.is_some() && minimum <= maximum,
            "missing" | "invalid" => minimum.is_none() && maximum.is_none(),
            _ => false,
        };
        if !valid
            || self.metric == "humidity"
                && minimum
                    .iter()
                    .chain(&maximum)
                    .any(|v| v < &Decimal::from(0) || v > &Decimal::from(100))
        {
            invalid!(condition=>"Condición o límites incompatibles con la magnitud.");
        }
        Ok(Predicate {
            condition: self.condition.clone(),
            minimum,
            maximum,
        })
    }
}

impl Predicate {
    pub fn classify(&self, interval: &sensor_coverage::Interval) -> laravel::Result<State> {
        if interval.reason == Some("partial_aggregate_window") {
            return Ok(State::Unknown);
        }
        let outside = match self.condition.as_str() {
            "missing" => interval.numeric_value.is_none(),
            "invalid" => {
                let Some(summary) = &interval.summary else {
                    return Ok(State::Unknown);
                };
                summary["invalid_count"].as_i64().unwrap_or_default() > 0
            }
            _ => {
                let Some(value) = interval.numeric_value.as_deref() else {
                    return Ok(State::Unknown);
                };
                let value = value.parse::<Decimal>()?;
                self.minimum.as_ref().is_some_and(|v| value < *v) || self.maximum.as_ref().is_some_and(|v| value > *v)
            }
        };
        Ok(if outside {
            State::MeasuredOutside
        } else {
            State::WithinRange
        })
    }
}

pub async fn publish(
    chamber: i64,
    actor: i64,
    command: Uuid,
    expected: i32,
    reason: &str,
    rules: &[Rule],
) -> laravel::Result<Value> {
    if reason.trim().is_empty() {
        invalid!(reason=>"Indica el motivo.");
    }
    let mut keys = std::collections::BTreeSet::new();
    for rule in rules {
        rule.response.validate()?;
        rule.predicate()?;
        if !rule
            .key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || !keys.insert(&rule.key)
            || rule.window_minutes.is_some_and(|w| w < rule.duration_minutes)
        {
            invalid!(rules=>"Usa claves únicas alfanuméricas y ventanas no inferiores al umbral.");
        }
    }
    let payload = json!(rules);
    let revision = expected + 1;
    db::transaction(async |_| {
        db::query!("SELECT id FROM chambers WHERE id={chamber} AND kind<>'terminal' FOR UPDATE")
            .scalar::<i64>()
            .await?
            .or_abort(404)?;
        if let Some(old) = db::query!("SELECT to_jsonb(v)-'actor_id' FROM alert_rule_versions v WHERE command_id={command}")
            .scalar::<Value>()
            .await?
        {
            if old["chamber_id"] != chamber
                || old["revision"] != revision
                || old["rules"] != payload
                || old["reason"] != reason
            {
                return Err(laravel::abort(409));
            }
            return Ok(old);
        }
        for rule in rules {
            if let Some(sensor) = rule.sensor_id {
                db::query!("SELECT id FROM sensors WHERE id={sensor} AND metric={rule.metric}")
                    .scalar::<i64>()
                    .await?
                    .or_abort(422)?;
            }
        }
        let now = laravel::now().timestamp();
        let effective = conditions::closed_at(now)?.checked_add(5.minutes())?;
        let stored = db::query!(
            "INSERT INTO alert_rule_versions(chamber_id,actor_id,command_id,revision,reason,recorded_at,effective_at,rules)
            SELECT {chamber},{actor},{command},{revision},{reason},{now},{effective},{payload}
            WHERE {expected}=(SELECT coalesce(max(revision),0) FROM alert_rule_versions WHERE chamber_id={chamber})
            ON CONFLICT DO NOTHING RETURNING to_jsonb(alert_rule_versions)-'actor_id'"
        )
        .insert_returning_as::<Value>()
        .await?
        .or_abort(409)?;
        db::query!("SELECT request_evaluation({chamber},{effective})")
            .statement()
            .await?;
        Ok(stored)
    })
    .await
}

#[derive(db::FromRow)]
pub struct Version {
    pub id: i64,
    pub effective_at: Timestamp,
    pub until: Option<Timestamp>,
    #[db(json)]
    pub rules: Vec<Rule>,
}

pub async fn versions(chamber: i64, from: Option<Timestamp>) -> laravel::Result<Vec<Version>> {
    db::query!("SELECT * FROM (SELECT id,effective_at,lead(effective_at) OVER (ORDER BY revision) AS until,rules
        FROM alert_rule_versions WHERE chamber_id={chamber}) v WHERE {from}::timestamptz IS NULL OR until IS NULL OR until>={from} ORDER BY id").select_as().await
}
