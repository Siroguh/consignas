use laravel::db;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enrollment {
    pub installation_key: String,
    pub name: String,
    pub epoch_key: String,
    pub sensors: Vec<Sensor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sensor {
    pub entity_key: String,
    pub name: String,
    pub metric: String,
}

pub async fn enroll(input: &Enrollment) -> laravel::Result<i64> {
    if input.name.trim().is_empty()
        || input.epoch_key.trim().is_empty()
        || input.epoch_key.len() > 255
        || input.sensors.is_empty()
        || input.sensors.len() > 1000
        || input.sensors.iter().any(|sensor| {
            !sensor.entity_key.starts_with("sensor.")
                || sensor.entity_key.len() > 255
                || sensor.name.trim().is_empty()
                || !matches!(sensor.metric.as_str(), "temperature" | "humidity")
        })
    {
        return Err(laravel::abort(422));
    }

    db::transaction(async |_| {
        let inserted = db::query!(
            "INSERT INTO sources (installation_key, name) VALUES ({input.installation_key}::uuid, {input.name})
             ON CONFLICT (installation_key) DO NOTHING"
        )
        .insert()
        .await?;
        let source = db::query!(
            "SELECT id FROM sources WHERE installation_key = {input.installation_key}::uuid
             AND archived_at IS NULL FOR UPDATE"
        )
        .scalar::<i64>()
        .await?
        .or_abort(409)?;
        if inserted.rows_affected() > 0 {
            let now = laravel::now();
            db::query!(
                "INSERT INTO source_reading_storage(source_id,mode,through_id,started_at,completed_at)
                VALUES ({source},'five_minute',0,{now},{now})"
            )
            .insert()
            .await?;
        }
        let contract = json!({
            "protocol_version": "1", "namespace": "ha-report-v1",
            "identity": "capture_uuid_persisted_before_delivery", "payload": "json-bytes-v1",
        });
        db::query!(
            "INSERT INTO source_epochs (source_id, epoch_key, identity_contract)
             VALUES ({source}, {input.epoch_key}, {contract})
             ON CONFLICT (source_id, epoch_key) DO NOTHING"
        )
        .insert()
        .await?;
        db::query!(
            "SELECT id FROM source_epochs WHERE source_id = {source} AND epoch_key = {input.epoch_key}
             AND identity_contract = {contract}"
        )
        .scalar::<i64>()
        .await?
        .or_abort(409)?;
        for sensor in &input.sensors {
            db::query!(
                "INSERT INTO sensors (source_id, entity_key, metric, name)
                 VALUES ({source}, {sensor.entity_key}, {sensor.metric}, {sensor.name})
                 ON CONFLICT (source_id, entity_key) DO NOTHING"
            )
            .insert()
            .await?;
            db::query!(
                "SELECT id FROM sensors WHERE source_id = {source} AND entity_key = {sensor.entity_key}
                 AND metric = {sensor.metric} AND archived_at IS NULL"
            )
            .scalar::<i64>()
            .await?
            .or_abort(409)?;
        }
        Ok(source)
    })
    .await
}
