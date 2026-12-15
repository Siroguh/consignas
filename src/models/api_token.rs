use laravel::auth::{Authenticatable, policy};
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "api_tokens")]
pub struct ApiKey {
    pub id: i64,
    pub actor_id: i64,
    pub name: String,
    #[serde(skip)]
    pub token_sha256: String,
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

#[derive(Clone)]
pub enum ApiToken {
    Terminal,
    Key(ApiKey),
}

impl ApiToken {
    pub(super) fn allows(&self, permission: impl FnOnce(&ApiKey) -> bool) -> bool {
        match self {
            Self::Terminal => true,
            Self::Key(key) => permission(key),
        }
    }
}

impl Authenticatable for ApiToken {
    type Id = String;

    fn auth_id(&self) -> String {
        match self {
            Self::Terminal => "terminal".into(),
            Self::Key(key) => format!("key:{}", key.id),
        }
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
    pub fn read(_: &ApiToken) -> bool {
        true
    }

    pub fn write(token: &ApiToken) -> bool {
        token.allows(|key| key.can_write_catalogue)
    }
}
