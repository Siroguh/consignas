use laravel::auth::{Authenticatable, policy};
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct ApiToken {
    pub id: i64,
    pub actor_id: i64,
    pub name: String,
    #[serde(skip)]
    pub token_sha256: String,
    #[serde(skip)]
    pub terminal_email: Option<String>,
    #[default]
    pub can_write_catalogue: bool,
    #[default]
    pub can_write_plans: bool,
    #[default]
    pub can_write_production: bool,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
}

impl Authenticatable for ApiToken {
    type Id = i64;

    fn auth_id(&self) -> i64 {
        self.id
    }
    fn auth_password(&self) -> Option<&PasswordHash> {
        None
    }
    fn remember_token(&self) -> Option<&str> {
        None
    }
}

pub struct CataloguePolicy;

#[policy]
impl CataloguePolicy {
    pub fn read(token: &ApiToken) -> bool {
        token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }

    pub fn write(token: &ApiToken) -> bool {
        token.can_write_catalogue && token.revoked_at.is_none() && token.expires_at > laravel::now().timestamp()
    }
}
