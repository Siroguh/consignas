#[path = "support/rules.rs"]
mod rules;
#[path = "support/stock.rs"]
mod stock;
use app::actions::{api_tokens, production_commands};
use aws_lc_rs::{
    rand::SystemRandom,
    rsa::{KeyPair, KeySize, PublicKeyComponents},
    signature::{KeyPair as _, RSA_PKCS1_SHA256},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use laravel::{db, http::client, testing::prelude::*};
use serde_json::Value;

const SESSIONS: &str = "/api/terminal-sessions";
const ASSERTION: &str = "cf-access-jwt-assertion";
const EMAIL: &str = "operator@example.org";
const DEV_KEY: &str = "local-bridge-test-key-for-this-application";

fn cloudflare() -> Application {
    app::testing::configure()
        .with_env("CF_ACCESS_TEAM", "consignas-test")
        .with_env("CF_ACCESS_AUD", "terminal")
        .with_env("TERMINAL_DEV_KEY", DEV_KEY)
        .create()
}

#[laravel::test(app = cloudflare)]
async fn terminal_sessions_end_after_one_hour_even_if_access_is_still_valid(app: Application) -> laravel::Result<()> {
    let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let _http = client::fake().with(
        "consignas-test.cloudflareaccess.com/cdn-cgi/access/certs",
        certificates(&key),
    );
    let mut identity = claims();
    identity["exp"] = json!(laravel::now().timestamp().as_second() + 7200);
    let response = app
        .post(SESSIONS)
        .header(ASSERTION, sign(&key, &identity))
        .header("x-terminal-upgrade", "websocket")
        .await;
    response.assert_no_content();
    let session = format!("tty.{}", response.header("x-terminal-session").unwrap());
    app.get("/api/operator")
        .token(&session)
        .await
        .assert_ok()
        .assert_json_path("workspace", "terminal");
    app.travel(1.hours());
    app.get("/api/operator").token(&session).await.assert_unauthorized();
    Ok(())
}

fn claims() -> Value {
    json!({
        "iss": "https://consignas-test.cloudflareaccess.com",
        "aud": ["terminal"], "email": EMAIL, "sub": "operator-1",
        "exp": laravel::now().timestamp().as_second() + 300,
    })
}

fn certificates(key: &KeyPair) -> Value {
    let public = PublicKeyComponents::<Vec<u8>>::from(key.public_key());
    json!({"keys": [{
        "kty": "RSA", "alg": "RS256", "kid": "test-key", "use": "sig",
        "n": BASE64.encode(public.n), "e": BASE64.encode(public.e),
    }]})
}

fn sign(key: &KeyPair, claims: &Value) -> String {
    let header = BASE64.encode(r#"{"alg":"RS256","kid":"test-key"}"#);
    let message = format!("{header}.{}", BASE64.encode(claims.to_string()));
    let mut signature = vec![0; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{message}.{}", BASE64.encode(signature))
}

#[laravel::test(app = cloudflare)]
async fn terminal_login_has_full_access_without_a_local_account_and_expires_with_access(
    app: Application,
) -> laravel::Result<()> {
    let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let http = client::fake().with(
        "consignas-test.cloudflareaccess.com/cdn-cgi/access/certs",
        certificates(&key),
    );
    let assertion = sign(&key, &claims());
    app.post(SESSIONS)
        .header(ASSERTION, &assertion)
        .await
        .assert_no_content()
        .assert_header("x-terminal-session", "page");
    let open = async || {
        let response = app
            .post(SESSIONS)
            .header(ASSERTION, &assertion)
            .header("x-terminal-upgrade", "websocket")
            .await;
        response.assert_no_content().assert_header("cache-control", "no-store");
        let handle = response.header("x-terminal-session").unwrap();
        assert_eq!(handle.len(), 28);
        format!("tty.{handle}")
    };
    let first = open().await;
    let other = open().await;
    assert_ne!(first, other);
    http.assert_sent_count(1);
    app.delete("/api/terminal-sessions/current")
        .token(&other)
        .await
        .assert_no_content();
    app.get("/api/operator").token(&other).await.assert_unauthorized();
    app.get("/api/operator")
        .token(&first)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "workspace": "terminal", "can_write_production": true, "can_write_catalogue": true, "can_write_plans": true
        }));
    let response = app
        .post("/api/chambers")
        .token(&first)
        .json(
            json!({"command_id": laravel::str::uuid(), "code": "terminal-test", "kind": "chamber",
            "name": "Terminal test", "reason": "New location"}),
        )
        .await;
    response.assert_ok();
    let chamber = response.json()["id"].as_i64().unwrap();
    app.post(format!("/api/chambers/{chamber}/plan"))
        .token(&first)
        .json(json!({
            "command_id": laravel::str::uuid(), "title": "Curing", "reason": "Initial plan",
            "steps": [{"name": "Final", "duration_days": null, "temperature_min": "8", "temperature_max": "12",
                "humidity_min": "60", "humidity_max": "75","rules":rules::continuous("8")}]
        }))
        .await
        .assert_ok();
    let today = production_commands::today()?;
    let receipt = stock::place(-1, chamber, "TUI", "10", today, today).await?;
    app.post(format!("/api/chambers/{chamber}/manual-setpoints"))
        .token(&first)
        .json(json!({
            "command_id": laravel::str::uuid(), "expected_revision": receipt["setpoint"]["revision"],
            "reason": "Adjust temperature", "limits": {"temperature_min": "9", "temperature_max": "11",
                "humidity_min": "60", "humidity_max": "75"}
        }))
        .await
        .assert_ok()
        .assert_json_path("state.mode", "manual");
    app.travel(5.minutes());
    app.get("/api/operator").token(&first).await.assert_unauthorized();
    Ok(())
}

#[laravel::test]
async fn api_keys_keep_their_own_scopes_and_revocation(app: Application) -> laravel::Result<()> {
    let actor = db::query!("INSERT INTO actors(kind,label) VALUES('person','API client') RETURNING id")
        .insert_returning_id()
        .await?
        .unwrap();
    let (id, key) = api_tokens::issue(actor, "Plans", false, true, false, 1).await?;
    app.get("/api/operator")
        .token(&key)
        .await
        .assert_ok()
        .assert_exact_json(json!({
            "workspace": format!("key:{id}"), "can_write_production": false, "can_write_catalogue": false, "can_write_plans": true
        }));
    api_tokens::revoke(id).await?;
    app.get("/api/operator").token(&key).await.assert_unauthorized();
    Ok(())
}

#[laravel::test(app = cloudflare)]
async fn terminal_requires_a_valid_assertion_for_this_application(app: Application) {
    let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let http = client::fake().with(
        "consignas-test.cloudflareaccess.com/cdn-cgi/access/certs",
        certificates(&key),
    );
    app.post(SESSIONS)
        .token(DEV_KEY)
        .header("cf-access-authenticated-user-email", EMAIL)
        .header("tailscale-user-login", EMAIL)
        .await
        .assert_unauthorized();
    http.assert_nothing_sent();
    for (field, value) in [
        ("iss", json!("https://other.cloudflareaccess.com")),
        ("aud", json!(["other"])),
        ("exp", json!(1)),
        ("email", Value::Null),
        ("email", json!("")),
    ] {
        let mut invalid = claims();
        invalid[field] = value;
        app.post(SESSIONS)
            .header(ASSERTION, sign(&key, &invalid))
            .await
            .assert_unauthorized();
    }
    let other = KeyPair::generate(KeySize::Rsa2048).unwrap();
    app.post(SESSIONS)
        .header(ASSERTION, sign(&other, &claims()))
        .await
        .assert_unauthorized();
}
