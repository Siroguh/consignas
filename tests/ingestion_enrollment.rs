use app::actions::ingestion_sources::{Enrollment, Sensor, enroll};
use laravel::testing::prelude::*;

#[laravel::test]
async fn enrollment_is_repeatable_and_never_rewrites_a_sensors_metric(app: Application) -> laravel::Result<()> {
    let mut input = Enrollment {
        installation_key: "00000000-0000-0000-0000-000000000001".into(),
        name: "Home Assistant".into(),
        epoch_key: "capture-v1".into(),
        sensors: vec![Sensor {
            entity_key: "sensor.temperature".into(),
            name: "Temperature".into(),
            metric: "temperature".into(),
        }],
    };
    let source = enroll(&input).await?;
    assert_eq!(enroll(&input).await?, source);
    app.assert_database_count("sources", 1).await;
    app.assert_database_count("source_epochs", 1).await;
    app.assert_database_count("sensors", 1).await;
    app.assert_database_has(
        "source_reading_storage",
        json!({"source_id":source,"mode":"five_minute"}),
    )
    .await;

    input.epoch_key = "a-new-epoch".into();
    input.sensors[0].metric = "humidity".into();
    assert!(enroll(&input).await.is_err());
    app.assert_database_count("source_epochs", 1).await;
    app.assert_database_has("sensors", json!({"source_id": source, "metric": "temperature"}))
        .await;
    Ok(())
}
