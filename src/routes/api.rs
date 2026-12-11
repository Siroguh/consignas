use laravel::auth::Authenticate;
use laravel::http::middleware::LimitBody;
use laravel::prelude::*;
use serde_json::json;

use crate::http::{
    guards::{ApiTokens, HomeAssistantToken},
    handlers::{
        capture_events, chamber_plan_previews, chamber_plan_revision_assignments, chamber_plan_revisions,
        chamber_plans, chamber_sensors, chamber_setpoint_history, chamber_setpoints, chambers, deviation_runs,
        history_pages, incident_actions, incident_management, incident_revisions, incidents, ingestion_batches,
        ingestion_sources, lot_incidents, lot_intake_revisions, lot_intakes, lot_portions, lot_revisions, lot_routes,
        lot_trace, lots, manual_setpoint_withdrawals, manual_setpoints, movement_revisions, observation_versions,
        plan_versions, plans, portion_movements, report_identity_resolutions, sensor_archives, sensor_changes,
        sensor_coverage, sensor_deviations, sensor_mapping_revisions, sensor_processing, sensor_readings, sensors,
        source_processing, sources,
    },
};

pub fn routes(route: &mut Router) {
    route
        .post(
            "/ingestion/reading-windows",
            crate::http::handlers::ingestion_windows::store,
        )
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .post("/ingestion/batches", ingestion_batches::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));

    route
        .get("/ingestion/source", ingestion_sources::show)
        .middleware(Authenticate::via::<HomeAssistantToken>());

    route
        .post("/ingestion/history-pages", history_pages::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));
    route
        .post("/ingestion/capture-events", capture_events::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));

    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.get(
            "/home-assistant/operations",
            crate::http::handlers::home_assistant::index,
        );
        route.get(
            "/home-assistant/forms/{operation}",
            crate::http::handlers::home_assistant::show,
        );
        route
            .prefix("/home-assistant/workspace")
            .middleware(crate::http::middleware::present_resource)
            .group(resources);
        resources(route);
    });
    route.fallback(async || laravel::abort(404));
}

pub fn resources(route: &mut Router) {
    route.get(
        "/sensors/{sensor}/reading-windows",
        crate::http::handlers::sensor_reading_windows::index,
    );
    use crate::http::handlers::{
        lot_history, lot_registration_publications, lot_registration_revisions, lot_registrations,
    };
    route.get("/lot-registrations", lot_registrations::index);
    route
        .post("/lot-registrations", lot_registrations::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/lot-registrations/{registration}", lot_registrations::show);
    route
        .patch("/lot-registrations/{registration}", lot_registrations::update)
        .middleware(LimitBody::megabytes(1));
    route.get(
        "/lot-registrations/{registration}/revisions",
        lot_registration_revisions::index,
    );
    route
        .post(
            "/lot-registrations/{registration}/publication",
            lot_registration_publications::store,
        )
        .middleware(LimitBody::megabytes(1));
    route.get("/lots/{lot}/history-knowledge", lot_history::show);
    route
        .patch("/lots/{lot}/history-knowledge", lot_history::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/deviation-runs/{run}", deviation_runs::show);
    route.get("/chambers/{chamber}/deviation-runs", deviation_runs::index);
    route.get("/lots", lots::index);
    route.get("/lots/{lot}", lots::show);
    route.get("/lots/{lot}/intake", lot_intakes::show);
    route
        .patch("/lots/{lot}/intake", lot_intake_revisions::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/lots/{lot}/intake/revisions", lot_intake_revisions::index);
    route.get("/lots/{lot}/intake/revisions/{revision}", lot_intake_revisions::show);
    route
        .patch("/lots/{lot}", lots::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/lots/{lot}/portions", lot_portions::index);
    route.get("/lots/{lot}/trace", lot_trace::show);
    route.get("/lots/{lot}/route", lot_routes::show);
    route.get("/lots/{lot}/revisions", lot_revisions::index);
    route.get("/lots/{lot}/revisions/{revision}", lot_revisions::show);
    route
        .post("/lots/{lot}/revisions", lot_revisions::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/incidents", incidents::index);
    route.get("/incidents/{incident}", incidents::show);
    route
        .post("/incidents", incidents::store)
        .middleware(LimitBody::megabytes(1));
    route
        .patch("/incidents/{incident}", incidents::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/lots/{lot}/incidents", lot_incidents::index);
    route
        .post("/lots/{lot}/incidents", lot_incidents::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/incidents/{incident}/revisions", incident_revisions::index);
    route
        .patch("/incidents/{incident}/management", incident_management::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/incidents/{incident}/actions", incident_actions::index);
    route
        .post("/incidents/{incident}/actions", incident_actions::store)
        .middleware(LimitBody::megabytes(1));
    route
        .patch("/incidents/{incident}/actions/{action}", incident_actions::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/movements/{movement}/revisions", movement_revisions::index);
    route.get("/movements/{movement}", crate::http::handlers::movements::show);
    route
        .patch("/movements/{movement}", crate::http::handlers::movements::update)
        .middleware(LimitBody::megabytes(1));
    route
        .post("/movements/{movement}/revisions", movement_revisions::store)
        .middleware(LimitBody::megabytes(1));
    route.post("/lots", lots::store).middleware(LimitBody::megabytes(1));
    route
        .post("/lot-portions/{portion}/movements", portion_movements::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers/{chamber}/setpoint", chamber_setpoints::show);
    route.get("/chambers/{chamber}/setpoint-history", chamber_setpoint_history::index);
    route.get("/chambers/{chamber}/manual-setpoints", manual_setpoints::index);
    route
        .post("/chambers/{chamber}/manual-setpoints", manual_setpoints::store)
        .middleware(LimitBody::megabytes(1));
    route
        .post(
            "/chambers/{chamber}/manual-setpoint-withdrawals",
            manual_setpoint_withdrawals::store,
        )
        .middleware(LimitBody::megabytes(1));
    route.get("/plans", plans::index);
    route.get("/plans/{plan}", plans::show);
    route.get("/plans/{plan}/edits", crate::http::handlers::plan_edits::index);
    route.post("/plans", plans::store).middleware(LimitBody::megabytes(1));
    route
        .patch("/plans/{plan}", plans::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/plans/{plan}/versions", plan_versions::index);
    route.get("/plans/{plan}/versions/{revision}", plan_versions::show);
    route
        .patch("/plans/{plan}/versions/{revision}", plan_versions::update)
        .middleware(LimitBody::megabytes(1));
    route
        .post("/plans/{plan}/versions", plan_versions::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers", chambers::index);
    route.get("/chambers/{chamber}", chambers::show);
    route
        .post("/chambers", chambers::store)
        .middleware(LimitBody::megabytes(1));
    route
        .patch("/chambers/{chamber}", chambers::update)
        .middleware(LimitBody::megabytes(1));
    route.get(
        "/chambers/{chamber}/changes",
        crate::http::handlers::chamber_changes::index,
    );
    route
        .post(
            "/chambers/{chamber}/archive",
            crate::http::handlers::chamber_archives::store,
        )
        .middleware(LimitBody::megabytes(1));
    route
        .delete(
            "/chambers/{chamber}/archive",
            crate::http::handlers::chamber_archives::destroy,
        )
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers/{chamber}/sensors", chamber_sensors::index);
    route.get("/chambers/{chamber}/plan", chamber_plans::show);
    route
        .post("/chambers/{chamber}/plan", chamber_plans::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers/{chamber}/plan-revisions", chamber_plan_revisions::index);
    route.get(
        "/chambers/{chamber}/plan-revisions/{revision}",
        chamber_plan_revisions::show,
    );
    route.get(
        "/chambers/{chamber}/plan-revisions/{revision}/plan",
        chamber_plan_revision_assignments::show,
    );
    route.get("/chambers/{chamber}/plan-previews", chamber_plan_previews::show);
    route
        .post("/chambers/{chamber}/plan-revisions", chamber_plan_revisions::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/sensors", sensors::index);
    route
        .post("/sensors", sensors::store)
        .middleware(LimitBody::megabytes(1));
    route
        .patch("/sensors/{sensor}", sensors::update)
        .middleware(LimitBody::megabytes(1));
    route
        .post("/sensors/{sensor}/archive", sensor_archives::store)
        .middleware(LimitBody::megabytes(1));
    route
        .delete("/sensors/{sensor}/archive", sensor_archives::destroy)
        .middleware(LimitBody::megabytes(1));
    route.get("/sensors/{sensor}/changes", sensor_changes::index);
    route.get("/sensors/{sensor}/readings", sensor_readings::index);
    route.get("/reading-variants/{variant}/observations", observation_versions::index);
    route.get(
        "/reading-variants/{variant}/observations/{revision}",
        observation_versions::show,
    );
    route
        .post("/reading-variants/{variant}/observations", observation_versions::store)
        .middleware(LimitBody::megabytes(1));
    route.get(
        "/sensors/{sensor}/identity-resolutions",
        report_identity_resolutions::index,
    );
    route
        .post(
            "/sensors/{sensor}/identity-resolutions",
            report_identity_resolutions::store,
        )
        .middleware(LimitBody::megabytes(1));
    route.get(
        "/report-identity-resolutions/{resolution}",
        report_identity_resolutions::show,
    );
    route.get("/sensors/{sensor}/coverage", sensor_coverage::show);
    route.get("/sensors/{sensor}/deviations", sensor_deviations::show);
    route.get("/sensors/{sensor}/processing", sensor_processing::show);
    route.get("/sources", sources::index);
    route.get("/sources/{source}", sources::show);
    route.get("/sources/{source}/processing", source_processing::show);
    route.get("/sensors/{sensor}", sensors::show);
    route.get("/sensors/{sensor}/mappings", sensor_mapping_revisions::index);
    route.get("/sensors/{sensor}/mappings/{revision}", sensor_mapping_revisions::show);
    route
        .post("/sensors/{sensor}/mappings", sensor_mapping_revisions::store)
        .middleware(LimitBody::megabytes(1));
}
