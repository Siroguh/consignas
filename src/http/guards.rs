use laravel::auth::{Authenticatable, RequestGuard};
use laravel::container::singleton;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::services::HomeAssistant;
use crate::models::{ApiToken, User};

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
        let digest = hex::encode(Sha256::digest(token));
        let now = laravel::now();
        ApiToken::query()
            .filter(ApiToken::token_sha256.eq(digest) & ApiToken::revoked_at.is_null() & ApiToken::expires_at.gt(now))
            .first()
            .await
    }
}

#[singleton]
pub struct WebOperator;

impl RequestGuard for WebOperator {
    type User = ApiToken;

    async fn user(&self, request: &Request) -> laravel::Result<Option<ApiToken>> {
        let Some(user) = request.user::<User>().await? else {
            return Ok(None);
        };
        if user.actor_id.is_none() {
            return Err(laravel::abort(403));
        }
        let id = i64::try_from(user.id).map_err(|_| laravel::abort(403))?;
        let now = laravel::now();
        db::query!(
            "SELECT 0::bigint AS id, actor_id, name, ''::text AS token_sha256,
            can_write_catalogue, can_write_plans, can_write_production,
            {now}::timestamptz AS created_at, {now}::timestamptz + interval '1 day' AS expires_at,
            NULL::timestamptz AS revoked_at FROM users WHERE id = {id} AND actor_id IS NOT NULL"
        )
        .select_one_as()
        .await
    }
}
