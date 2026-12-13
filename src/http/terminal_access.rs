use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use laravel::http::{Request, client};
use laravel::prelude::*;
use laravel::{cache, str};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::services::TerminalAccess;
use crate::models::ApiToken;

#[derive(Deserialize)]
struct Identity {
    email: String,
    exp: i64,
}

pub async fn authorize(request: &Request) -> laravel::Result<(i64, i64)> {
    let config = laravel::config();
    let settings = config.section::<TerminalAccess>();
    let now = laravel::now().timestamp().as_second();
    let identity = match (&settings.team, &settings.audience) {
        (Some(team), Some(audience)) if !team.is_empty() && !audience.is_empty() => {
            let assertion = request.header("cf-access-jwt-assertion").or_abort(401)?;
            cloudflare(assertion, team, audience).await?
        }
        (None, None) if config.app.env.is_local() => {
            let key = settings
                .dev_key
                .as_deref()
                .filter(|key| key.len() >= 32)
                .or_abort(401)?;
            let provided = request.bearer_token().or_abort(401)?;
            if !bool::from(key.as_bytes().ct_eq(provided.as_bytes())) {
                return Err(laravel::abort(401));
            }
            Identity {
                email: request.header("tailscale-user-login").or_abort(401)?.to_owned(),
                exp: now + 3600,
            }
        }
        _ => return Err(laravel::abort(401)),
    };
    let token = ApiToken::query()
        .filter(
            ApiToken::terminal_email.eq(identity.email.to_ascii_lowercase())
                & ApiToken::revoked_at.is_null()
                & ApiToken::expires_at.gt(laravel::now()),
        )
        .first()
        .await?
        .or_abort(403)?;
    let expires = identity.exp.min(token.expires_at.as_second()).min(now + 3600);
    if expires <= now {
        return Err(laravel::abort(401));
    }
    Ok((token.id, expires))
}

async fn cloudflare(assertion: &str, team: &str, audience: &str) -> laravel::Result<Identity> {
    let header = decode_header(assertion).map_err(|_| laravel::abort(401))?;
    if header.alg != Algorithm::RS256 || !team.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err(laravel::abort(401));
    }
    let kid = header.kid.or_abort(401)?;
    let issuer = format!("https://{team}.cloudflareaccess.com");
    let keys: JwkSet = cache::remember(&format!("access:keys:{team}"), 5.minutes(), async || {
        let response = client::get(format!("{issuer}/cdn-cgi/access/certs"))
            .timeout(5.seconds())
            .await?;
        if !response.successful() {
            return Err(laravel::abort(503));
        }
        Ok(response.json::<JwkSet>()?)
    })
    .await?;
    let key = DecodingKey::from_jwk(keys.find(&kid).or_abort(401)?).map_err(|_| laravel::abort(401))?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation.validate_nbf = true;
    validation.leeway = 0;
    let verified = decode::<Identity>(assertion, &key, &validation).map_err(|_| laravel::abort(401))?;
    Ok(verified.claims)
}

pub async fn issue(token_id: i64, expires: i64) -> laravel::Result<String> {
    // ttyd 1.7.7 limits TTYD_USER to 29 bytes. Only the opaque handle crosses the PTY boundary.
    let handle = str::random(28);
    let ttl = expires - laravel::now().timestamp().as_second();
    if ttl <= 0 {
        return Err(laravel::abort(401));
    }
    cache::put(&session_key(&handle), (token_id, expires), ttl.seconds()).await?;
    Ok(handle)
}

pub async fn resolve(handle: &str) -> laravel::Result<Option<i64>> {
    let entry: Option<(i64, i64)> = cache::get(&session_key(handle)).await?;
    Ok(entry
        .filter(|(_, expires)| *expires > laravel::now().timestamp().as_second())
        .map(|(id, _)| id))
}

pub async fn close(handle: &str) -> laravel::Result<()> {
    cache::forget(&session_key(handle)).await?;
    Ok(())
}

fn session_key(handle: &str) -> String {
    format!("terminal:{}", hex::encode(Sha256::digest(handle)))
}
