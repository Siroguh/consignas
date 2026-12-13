use laravel::auth::{Authenticatable, RequestGuard};
use laravel::container::singleton;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::services::HomeAssistant;
use crate::models::ApiToken;

#[derive(Clone, db::FromRow)]
pub struct IngestionSource {
    pub id: i64,
}

impl Authenticatable for IngestionSource {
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

#[singleton]
pub struct HomeAssistantToken;

impl RequestGuard for HomeAssistantToken {
    type User = IngestionSource;

    async fn user(&self, request: &Request) -> laravel::Result<Option<IngestionSource>> {
        let config = laravel::config();
        let settings = config.section::<HomeAssistant>();
        let (Some(source), Some(expected), Some(token)) = (
            settings.source_id,
            settings.token_sha256.as_deref(),
            request.bearer_token(),
        ) else {
            return Ok(None);
        };
        let Ok(expected) = hex::decode(expected) else {
            return Ok(None);
        };
        let actual: [u8; 32] = Sha256::digest(token).into();
        if token.len() < 32 || !bool::from(actual.ct_eq(&expected)) {
            return Ok(None);
        }

        db::query!("SELECT id FROM sources WHERE id = {source} AND archived_at IS NULL")
            .select_one_as()
            .await
    }
}

#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = ApiToken;

    async fn user(&self, request: &Request) -> laravel::Result<Option<ApiToken>> {
        let Some(token) = request
            .bearer_token()
            .filter(|token| token.len() >= 32 && token.len() <= 256)
        else {
            return Ok(None);
        };
        let credential = if let Some(handle) = token.strip_prefix("tty.") {
            let Some(id) = super::terminal_access::resolve(handle).await? else {
                return Ok(None);
            };
            ApiToken::id.eq(id) & ApiToken::terminal_email.is_not_null()
        } else {
            let digest = hex::encode(Sha256::digest(token));
            ApiToken::token_sha256.eq(digest) & ApiToken::terminal_email.is_null()
        };
        let now = laravel::now();
        ApiToken::query()
            .filter(credential & ApiToken::revoked_at.is_null() & ApiToken::expires_at.gt(now))
            .first()
            .await
    }
}
