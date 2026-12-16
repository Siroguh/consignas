pub mod alert_rules;
pub mod api_tokens;
pub mod capture_events;
pub mod chamber_control;
pub mod chamber_plans;
pub mod chambers;
pub mod conditions;
pub mod deviation_context;
pub mod deviation_episodes;
pub mod deviation_processing;
pub mod incidents;
pub mod ingestion_sources;
pub mod lot_history;
pub mod lot_intake_revisions;
pub mod lot_intakes;
pub mod lot_quantities;
pub mod lot_registrations;
pub mod lot_revisions;
pub mod manual_setpoints;
pub mod movement_replay;
pub mod movement_revisions;
pub mod native_statistics;
pub mod plan_stages;
pub mod plans;
pub mod production;
pub mod production_commands;
pub mod reading_windows;
pub mod sensor_coverage;
pub mod sensor_deviations;
pub mod sensor_mappings;
pub mod sensors;
pub mod setpoint_incidents;

// Old sealed commands included the credential's actor and, for status changes, two optional assignment fields.
fn same_command(stored: &serde_json::Value, requested: &serde_json::Value) -> bool {
    if stored.get("actor_id").is_none() {
        return stored == requested;
    }
    let serde_json::Value::Object(mut fields) = stored.clone() else {
        return false;
    };
    fields.remove("actor_id");
    if stored["operation"] == "incident_status" && stored["change_responsible"] == false {
        fields.remove("change_responsible");
        fields.remove("responsible_actor_id");
    }
    requested.as_object() == Some(&fields)
}
