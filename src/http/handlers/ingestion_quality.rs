use crate::{
    actions::{conditions, sensor_coverage},
    http::guards::IngestionSource,
    models::{ApiToken, CataloguePolicy, Sensor},
};
use laravel::{prelude::*, time::Timestamp};
use serde_json::Value;

#[laravel::query]
pub struct Period {
    from: Option<Timestamp>,
    to: Option<Timestamp>,
}

impl Period {
    async fn report(&self, source: i64, sensor: Option<i64>) -> laravel::Result<Json<Value>> {
        let closed = conditions::closed_at(laravel::now().timestamp().checked_sub(2.minutes())?)?;
        let to = self.to.unwrap_or(closed);
        let from = self.from.unwrap_or(to.checked_sub(24.hours())?);
        if from >= to
            || to > closed
            || from != conditions::closed_at(from)?
            || to != conditions::closed_at(to)?
            || conditions::micros(from, to) > 48 * 3_600_000_000
        {
            return Err(laravel::abort(422));
        }
        sensor_coverage::quality(source, sensor, from, to).await.map(Json)
    }
}

pub async fn index(
    Authenticated(source): Authenticated<IngestionSource>,
    Query(period): Query<Period>,
) -> laravel::Result<Json<Value>> {
    period.report(source.id, None).await
}

pub async fn show(
    Authenticated(token): Authenticated<ApiToken>,
    sensor: Sensor,
    Query(period): Query<Period>,
) -> laravel::Result<Json<Value>> {
    token.authorize(CataloguePolicy::read, ()).await?;
    period.report(sensor.source_id, Some(sensor.id)).await
}
