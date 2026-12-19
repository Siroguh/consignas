use serde_json::{Value, json};

pub fn continuous(hours: &str) -> Value {
    ["temperature", "humidity"]
        .map(|metric| {
            json!({
                "metric": metric, "mode": "continuous", "duration_hours": hours, "window_hours": null,
                "permitted_below": "0", "permitted_above": "0",
                "response": {"severity":"error", "open_incident":true, "recovery_minutes":0}
            })
        })
        .into()
}
