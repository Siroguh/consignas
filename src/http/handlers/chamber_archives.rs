use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::Value;

use crate::actions::chambers::{self, Command};
use crate::models::{ApiToken, CataloguePolicy, Chamber};

#[laravel::input]
#[validate(authorize(CataloguePolicy::write))]
#[serde(deny_unknown_fields)]
pub struct ArchiveChamber {
    command_id: Uuid,
    #[validate(min_value(0), max_value(2147483646))]
    expected_revision: i32,
    #[validate(required, max_length(4096))]
    reason: String,
}

impl ArchiveChamber {
    fn command(self) -> Command {
        Command {
            command_id: self.command_id,
            expected_revision: self.expected_revision,
            reason: self.reason,
        }
    }
}

pub async fn store(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<ArchiveChamber>,
) -> laravel::Result<Json<Value>> {
    chambers::archive(chamber.id, token.actor_id, &input.command())
        .await
        .map(Json)
}

pub async fn destroy(
    Authenticated(token): Authenticated<ApiToken>,
    chamber: Chamber,
    Valid(input): Valid<ArchiveChamber>,
) -> laravel::Result<Json<Value>> {
    chambers::restore(chamber.id, token.actor_id, &input.command())
        .await
        .map(Json)
}
