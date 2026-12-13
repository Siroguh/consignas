use laravel::auth::policy;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde_json::Value;

use super::ApiToken;

#[model(table = "effective_plans")]
pub struct Plan {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub name_revision: i32,
    pub created_at: Timestamp,
    #[serde(skip)]
    pub actor_id: i64,
    pub reason: String,
    pub command_id: Uuid,
    #[serde(skip)]
    pub command_payload: Value,
    pub archived_at: Option<Timestamp>,
    pub chamber_id: Option<i64>,
}

pub struct PlanPolicy;

#[policy]
impl PlanPolicy {
    pub fn read(token: &ApiToken) -> bool {
        token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }

    pub fn write(token: &ApiToken) -> bool {
        token.can_write_plans && token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }
}
