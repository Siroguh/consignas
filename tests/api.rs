use laravel::testing::prelude::*;

#[laravel::test]
async fn the_api_reports_laravels_version(app: Application) {
    app.get("/api/version")
        .await
        .assert_ok()
        .assert_json(json!({ "laravel": laravel::VERSION }));
}

#[laravel::test]
async fn the_health_endpoint_returns_json_even_to_a_browser(app: Application) {
    app.get("/up")
        .header("accept", "text/html")
        .await
        .assert_ok()
        .assert_header("content-type", "application/json")
        .assert_exact_json(json!({ "status": "ok" }));
}

#[laravel::test]
async fn the_application_has_no_frontend_routes(app: Application) {
    for path in ["/", "/login", "/dashboard", "/favicon.ico", "/build/assets/app.js"] {
        app.get(path)
            .header("accept", "text/html")
            .await
            .assert_not_found()
            .assert_header("content-type", "application/json");
    }
    app.get("/api/sensors")
        .header("accept", "text/html")
        .await
        .assert_unauthorized()
        .assert_header("content-type", "application/json");
}
