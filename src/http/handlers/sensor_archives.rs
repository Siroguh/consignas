use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

use crate::actions::sensors::{self, Change, Command};
use crate::models::{ApiToken, CataloguePolicy, Sensor};

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct ArchiveSensor {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
}

impl ArchiveSensor {
    fn command(self) -> Command {
        Command {
            command_id: self.command_id,
            expected_revision: self.expected_revision,
            reason: self.reason,
        }
    }
}

pub async fn store(
    _: Authenticated<ApiToken>,
    sensor: Sensor,
    Valid(input): Valid<ArchiveSensor>,
) -> laravel::Result<Json<Value>> {
    sensors::change(sensor.id, super::UNATTRIBUTED, &input.command(), Change::Archive)
        .await
        .map(Json)
}

pub async fn destroy(
    _: Authenticated<ApiToken>,
    sensor: Sensor,
    Valid(input): Valid<ArchiveSensor>,
) -> laravel::Result<Json<Value>> {
    sensors::change(sensor.id, super::UNATTRIBUTED, &input.command(), Change::Restore)
        .await
        .map(Json)
}
