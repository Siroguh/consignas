use laravel::foundation::ApplicationBuilder;
use laravel::{Application, http::Json};
use serde_json::json;

use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_routing(|routing, _| {
            routing.api_prefix("").api(|route| {
                route.get("/up", async || Json(json!({ "status": "ok" })));
                route.prefix("/api").group(routes::api::routes);
                route.fallback(async || laravel::abort(404));
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
