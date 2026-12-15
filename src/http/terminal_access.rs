use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use laravel::http::{Request, client};
use laravel::prelude::*;
use laravel::{cache, str};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::services::TerminalAccess;

#[derive(Deserialize)]
struct Identity {
    email: String,
    exp: i64,
}

pub async fn authorize(request: &Request) -> laravel::Result<i64> {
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
            let login = request.header("tailscale-user-login").or_abort(401)?;
            if settings.dev_login.as_deref() != Some(login) {
                return Err(laravel::abort(403));
            }
            Identity {
                email: login.to_owned(),
                exp: now + 3600,
            }
        }
        _ => return Err(laravel::abort(401)),
    };
    if identity.email.trim().is_empty() || identity.exp <= now {
        return Err(laravel::abort(401));
    }
    Ok(identity.exp.min(now + 3600))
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

pub async fn issue(expires: i64) -> laravel::Result<String> {
    // ttyd 1.7.7 limits TTYD_USER to 29 bytes. Only the opaque handle crosses the PTY boundary.
    let handle = str::random(28);
    let ttl = expires - laravel::now().timestamp().as_second();
    if ttl <= 0 {
        return Err(laravel::abort(401));
    }
    cache::put(&session_key(&handle), expires, ttl.seconds()).await?;
    Ok(handle)
}

pub async fn active(handle: &str) -> laravel::Result<bool> {
    let expires: Option<i64> = cache::get(&session_key(handle)).await?;
    Ok(expires.is_some_and(|expiry| expiry > laravel::now().timestamp().as_second()))
}

pub async fn close(handle: &str) -> laravel::Result<()> {
    cache::forget(&session_key(handle)).await?;
    Ok(())
}

fn session_key(handle: &str) -> String {
    format!("terminal:admin:{}", hex::encode(Sha256::digest(handle)))
}
