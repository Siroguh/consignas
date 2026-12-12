use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::{
    guards::WebOperator,
    handlers::{sessions, workspace},
    middleware,
    workspace::operations,
};

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
    });
    route.middleware(Authenticate).group(|route| {
        route.post("/logout", sessions::destroy);
        route.get("/account", workspace::account);
        route
            .put("/account/password", sessions::update)
            .middleware(Throttle::per_minute(5).bucket("account-password"));
        route.middleware(Authenticate::via::<WebOperator>()).group(|route| {
            route.get("/", workspace::index);
            route.get("/operations", workspace::operations);
            route.get("/operations/{operation}", workspace::create);
            route.get("/operations/{operation}/open", workspace::show);
            route
                .prefix("/workspace")
                .middleware(middleware::present_resource)
                .group(|route| {
                    super::api::resources(route);
                });
            for operation in operations::all().into_iter().filter(|op| op.method != "get") {
                route.get(
                    &format!("/workspace{}{suffix}", operation.path, suffix = operation.form_suffix()),
                    workspace::create,
                );
            }
            route.get("/capture", workspace::capture);
            route.post("/capture/{kind}", workspace::store_capture);
        });
    });
}
