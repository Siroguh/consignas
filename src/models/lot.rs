use laravel::auth::policy;
use laravel::model::model;
use laravel::numeric::Decimal;
use laravel::time::civil::Date;

use super::ApiToken;

#[model(table = "effective_lots")]
pub struct Lot {
    pub id: i64,
    pub code: String,
    pub created_on: Date,
    pub unit: String,
    pub initial_quantity: Decimal,
    pub command_id: i64,
    pub revision_id: Option<i64>,
    pub revision: i32,
}

pub struct ProductionPolicy;

#[policy]
impl ProductionPolicy {
    pub fn read(token: &ApiToken) -> bool {
        token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }

    pub fn write(token: &ApiToken) -> bool {
        token.can_write_production && token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }
}
