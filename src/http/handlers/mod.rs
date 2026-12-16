pub mod alert_conditions;
pub mod alert_measurements;
pub mod alert_rule_versions;
pub mod alerts;
pub mod capture_events;
pub mod chamber_archives;
pub mod chamber_changes;
pub mod chamber_conditions;
pub mod chamber_plans;
pub mod chamber_sensors;
pub mod chamber_setpoint_history;
pub mod chamber_setpoints;
pub mod chambers;
pub mod deviation_runs;
pub mod incident_actions;
pub mod incident_management;
pub mod incident_revisions;
pub mod incidents;
pub mod ingestion_quality;
pub mod ingestion_sources;
pub mod ingestion_statistics;
pub mod ingestion_windows;
pub mod lot_history;
pub mod lot_intake_revisions;
pub mod lot_intakes;
pub mod lot_portions;
pub mod lot_quantities;
pub mod lot_registration_publications;
pub mod lot_registration_revisions;
pub mod lot_registrations;
pub mod lot_revisions;
pub mod lot_routes;
pub mod lot_trace;
pub mod lots;
pub mod manual_setpoint_withdrawals;
pub mod manual_setpoints;
pub mod movement_revisions;
pub mod movements;
pub mod occupancy;
pub mod operator;
pub mod plan_edits;
pub mod plan_versions;
pub mod plans;
pub mod portion_movements;
pub mod portion_reference_choices;
pub mod sensor_archives;
pub mod sensor_changes;
pub mod sensor_coverage;
pub mod sensor_deviations;
pub mod sensor_mapping_revisions;
pub mod sensor_processing;
pub mod sensor_reading_windows;
pub mod sensors;
pub mod source_processing;
pub mod sources;
pub mod terminal_sessions;

// Existing foreign keys require a value. Never associate an operation with the credential used to authorize it.
const UNATTRIBUTED: i64 = -1;

// Sealed receipts and their nested snapshots can predate anonymous operations.
fn record(mut data: serde_json::Value) -> laravel::http::Json<serde_json::Value> {
    fn redact(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.retain(|key, _| {
                    !matches!(
                        key.as_str(),
                        "actor_id" | "actor_name" | "updated_by" | "responsible_actor_id" | "change_responsible"
                    )
                });
                fields.values_mut().for_each(redact);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(redact),
            _ => {}
        }
    }
    redact(&mut data);
    laravel::http::Json(data)
}
