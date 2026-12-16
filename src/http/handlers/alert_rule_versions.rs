use crate::{
    actions::alert_rules,
    models::{ApiToken, Chamber, PlanPolicy},
};
use laravel::{db, prelude::*, str::Uuid};
use serde_json::{Value, json};

#[laravel::input]
#[validate(authorize(PlanPolicy::write))]
#[serde(deny_unknown_fields)]
pub struct Publication {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
    #[validate(max_items(100))]
    rules: Vec<alert_rules::Rule>,
}

pub async fn store(
    _: Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<Publication>,
) -> laravel::Result<Json<Value>> {
    alert_rules::publish(
        chamber.id,
        super::UNATTRIBUTED,
        input.command_id,
        input.expected_revision,
        &input.reason,
        &input.rules,
    )
    .await
    .map(Json)
}

#[laravel::query]
pub struct Filters {
    #[validate(min_value(1))]
    before: Option<i32>,
}

pub async fn index(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Query(q): Query<Filters>,
) -> laravel::Result<Json<Value>> {
    token.authorize(PlanPolicy::read, ()).await?;
    let mut data = db::query!(
        "SELECT to_jsonb(v)-'actor_id' FROM alert_rule_versions v WHERE chamber_id={chamber.id}
        AND ({q.before}::integer IS NULL OR revision<{q.before}) ORDER BY revision DESC LIMIT 21"
    )
    .select_as::<Value>()
    .await?;
    let next = if data.len() > 20 {
        data.truncate(20);
        data[19]["revision"].as_i64()
    } else {
        None
    };
    Ok(Json(json!({"data":data,"next_before":next})))
}
