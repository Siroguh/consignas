use laravel::foundation::ApplicationBuilder;
use laravel::{Application, http::Json, inertia, model};
use serde_json::json;

use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<crate::models::User>>();
        })
        .with_middleware(|middleware, config| {
            let proxy = config.section::<crate::config::services::ReverseProxy>();
            if let Some(addresses) = &proxy.trusted_proxies {
                middleware.trust_proxies(
                    addresses
                        .split(',')
                        .map(str::trim)
                        .filter(|address| !address.is_empty()),
                );
            }
            middleware.web(|web| {
                web.append(inertia::middleware(crate::http::middleware::HandleInertiaRequests));
            });
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes);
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
