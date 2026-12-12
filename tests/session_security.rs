use app::models::User;
use laravel::testing::{TestResponse, prelude::*};

fn without_trusted_proxies() -> Application {
    app::testing::configure().with_env("TRUSTED_PROXIES", "").create()
}

fn with_trusted_proxies() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "192.0.2.10, 192.0.2.20, 2001:db8::10")
        .create()
}

async fn login(app: &Application, user: &User) -> TestResponse {
    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    response.assert_redirect_to("/").assert_authenticated_as(user);
    response
}

async fn failed_login(app: &Application, user: &User, peer: [u8; 4], forwarded: &str) -> TestResponse {
    app.post("/login")
        .with_ip(peer)
        .header("x-forwarded-for", forwarded)
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
}

#[laravel::test(app = without_trusted_proxies)]
async fn password_changes_require_a_session(app: Application) {
    app.put("/account/password")
        .form([("current_password", "wrong-password")])
        .await
        .assert_redirect_to("/login");
}

#[laravel::test(app = without_trusted_proxies)]
async fn password_attempts_are_limited_before_validation_per_user_across_ips_and_sessions(
    app: Application,
) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    let session = login(&app, &user).await;
    let other_session = login(&app, &user).await;
    let another_user = User::factory().create().await?;
    let another_session = login(&app, &another_user).await;
    let invalid_password = [
        ("current_password", "wrong-password"),
        ("password", "new-password-123"),
        ("password_confirmation", "new-password-123"),
    ];

    for _ in 0..5 {
        app.put("/account/password")
            .with_cookies_from(&session)
            .with_ip([203, 0, 113, 1])
            .from("/account")
            .form(invalid_password)
            .await
            .assert_redirect_back_with_errors(&["current_password"]);
    }
    app.put("/account/password")
        .with_cookies_from(&session)
        .with_ip([203, 0, 113, 1])
        .form(invalid_password)
        .await
        .assert_status(429);
    app.put("/account/password")
        .with_cookies_from(&other_session)
        .with_ip([203, 0, 113, 2])
        .form(invalid_password)
        .await
        .assert_status(429);
    app.put("/account/password")
        .with_cookies_from(&another_session)
        .with_ip([203, 0, 113, 1])
        .from("/account")
        .form(invalid_password)
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    login(&app, &user).await;
    Ok(())
}

#[laravel::test(app = without_trusted_proxies)]
async fn changing_password_preserves_the_current_session_and_revokes_other_sessions(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let current = login(&app, &user).await;
    let other = login(&app, &user).await;
    app.get("/account").with_cookies_from(&other).await.assert_ok();

    let changed = app
        .put("/account/password")
        .with_cookies_from(&current)
        .form([
            ("current_password", "password"),
            ("password", "new-password-123"),
            ("password_confirmation", "new-password-123"),
        ])
        .await;
    changed.assert_redirect_to("/account").assert_authenticated_as(&user);
    app.get("/account")
        .with_cookies_from(&changed)
        .await
        .assert_ok()
        .assert_authenticated_as(&user);
    app.get("/account")
        .with_cookies_from(&other)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_guest();
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "new-password-123")])
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);
    Ok(())
}

#[laravel::test(app = with_trusted_proxies)]
async fn trusted_proxy_clients_have_separate_login_limits(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    for _ in 0..5 {
        failed_login(&app, &user, [192, 0, 2, 10], "203.0.113.1")
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }
    failed_login(&app, &user, [192, 0, 2, 10], "203.0.113.1")
        .await
        .assert_status(429);
    failed_login(&app, &user, [192, 0, 2, 10], "203.0.113.2")
        .await
        .assert_redirect_back_with_errors(&["email"]);
    Ok(())
}

#[laravel::test(app = with_trusted_proxies)]
async fn untrusted_peers_cannot_spoof_login_limit_addresses(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    for last in 1..=5 {
        failed_login(&app, &user, [192, 0, 2, 11], &format!("203.0.113.{last}"))
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }
    failed_login(&app, &user, [192, 0, 2, 11], "203.0.113.6")
        .await
        .assert_status(429);
    Ok(())
}

#[laravel::test(app = without_trusted_proxies)]
async fn empty_proxy_configuration_ignores_forwarded_login_addresses(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    for last in 1..=5 {
        failed_login(&app, &user, [192, 0, 2, 10], &format!("203.0.113.{last}"))
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }
    failed_login(&app, &user, [192, 0, 2, 10], "203.0.113.6")
        .await
        .assert_status(429);
    Ok(())
}

#[laravel::test(app = with_trusted_proxies)]
async fn proxy_chains_use_the_nearest_untrusted_client_for_login_limits(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let user = User::factory().create().await?;
    for last in 1..=5 {
        failed_login(
            &app,
            &user,
            [192, 0, 2, 10],
            &format!("198.51.100.{last}, 203.0.113.7, 192.0.2.20"),
        )
        .await
        .assert_redirect_back_with_errors(&["email"]);
    }
    failed_login(&app, &user, [192, 0, 2, 10], "198.51.100.6, 203.0.113.7, 192.0.2.20")
        .await
        .assert_status(429);
    failed_login(&app, &user, [192, 0, 2, 10], "198.51.100.6, 203.0.113.8, 192.0.2.20")
        .await
        .assert_redirect_back_with_errors(&["email"]);
    Ok(())
}

#[test]
fn invalid_trusted_proxy_configuration_prevents_startup() {
    for value in [
        "*",
        "192.0.2.10,*",
        "192.0.2.0/24",
        "proxy.example.test",
        "192.0.2.999",
        "192.0.2.10,",
        "192.0.2.10,,192.0.2.20",
        "192.0.2.10:8080",
    ] {
        let error = app::testing::configure()
            .with_env("TRUSTED_PROXIES", value)
            .try_create()
            .expect_err("invalid proxy configuration must prevent startup");
        assert!(error.to_string().contains("TRUSTED_PROXIES"), "{error}");
    }
}
