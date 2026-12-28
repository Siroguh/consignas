use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;

use crate::http::{
    guards::{ApiTokens, HomeAssistantToken},
    handlers::*,
};

pub fn routes(route: &mut Router) {
    route
        .post("/terminal-sessions", terminal_sessions::store)
        .middleware(Throttle::per_minute(120).bucket("terminal-sessions"))
        .middleware(LimitBody::megabytes(1));

    route
        .post("/ingestion/statistics", ingestion_statistics::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));

    route
        .post("/ingestion/reading-windows", ingestion_windows::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));

    route
        .get("/ingestion/quality", ingestion_quality::index)
        .middleware(Authenticate::via::<HomeAssistantToken>());
    route
        .get("/ingestion/source", ingestion_sources::show)
        .middleware(Authenticate::via::<HomeAssistantToken>());

    route
        .post("/ingestion/capture-events", capture_events::store)
        .middleware(Authenticate::via::<HomeAssistantToken>())
        .middleware(LimitBody::megabytes(1));

    route.middleware(Authenticate::via::<ApiTokens>()).group(resources);
}

fn resources(route: &mut Router) {
    route.delete("/terminal-sessions/current", terminal_sessions::destroy);
    route.get("/operator", operator::show);
    route.get("/occupancy", occupancy::show);
    route.get("/alert-conditions", alert_conditions::index);
    route.get("/chambers/{chamber}/alert-rule-versions", alert_rule_versions::index);
    route
        .post("/chambers/{chamber}/alert-rule-versions", alert_rule_versions::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/alerts", alerts::index);
    route.get("/alerts/{alert}", alerts::show);
    route.get("/alerts/{alert}/measurements", alert_measurements::index);
    route.get("/chambers/{chamber}/conditions", chamber_conditions::show);
    route.get("/sensors/{sensor}/reading-windows", sensor_reading_windows::index);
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
    route.get("/lots", lots::index);
    route.get("/lots/{lot}", lots::show);
    route
        .patch("/lots/{lot}/quantity", lot_quantities::update)
        .middleware(LimitBody::megabytes(1));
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
    route.get("/incidents", incidents::index);
    route.get("/incidents/{incident}", incidents::show);
    route
        .delete("/incidents/{incident}", incidents::destroy)
        .middleware(LimitBody::megabytes(1));
    route
        .post("/incidents", incidents::store)
        .middleware(LimitBody::megabytes(1));
    route
        .patch("/incidents/{incident}", incidents::update)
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
    route.get("/movements/{movement}", movements::show);
    route
        .patch("/movements/{movement}", movements::update)
        .middleware(LimitBody::megabytes(1));
    route.post("/lots", lots::store).middleware(LimitBody::megabytes(1));
    route
        .post("/lot-portions/{portion}/distributions", portion_distributions::store)
        .middleware(LimitBody::megabytes(1));
    route.get(
        "/lot-portions/{portion}/departure-reference-choices",
        portion_reference_choices::index,
    );
    route
        .post("/lot-portions/{portion}/movements", portion_movements::store)
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers/{chamber}/setpoint", chamber_setpoints::show);
    route.get(
        "/chambers/{chamber}/setpoint-confirmations/create",
        setpoint_confirmations::create,
    );
    route
        .post(
            "/chambers/{chamber}/setpoint-confirmations",
            setpoint_confirmations::store,
        )
        .middleware(LimitBody::megabytes(1));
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
    route
        .patch("/plans/{plan}", plans::update)
        .middleware(LimitBody::megabytes(1));
    route.get("/plans/{plan}/edits", plan_edits::index);
    route.post("/plans", plans::store).middleware(LimitBody::megabytes(1));
    route.get("/plans/{plan}/versions", plan_versions::index);
    route.get("/plans/{plan}/versions/{revision}", plan_versions::show);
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
    route.get("/chambers/{chamber}/changes", chamber_changes::index);
    route
        .post("/chambers/{chamber}/archive", chamber_archives::store)
        .middleware(LimitBody::megabytes(1));
    route
        .delete("/chambers/{chamber}/archive", chamber_archives::destroy)
        .middleware(LimitBody::megabytes(1));
    route.get("/chambers/{chamber}/sensors", chamber_sensors::index);
    route.get("/chambers/{chamber}/plan", chamber_plans::show);
    route
        .post("/chambers/{chamber}/plan", chamber_plans::store)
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
    route.get("/sensors/{sensor}/coverage", sensor_coverage::show);
    route.get("/sensors/{sensor}/quality", ingestion_quality::show);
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
