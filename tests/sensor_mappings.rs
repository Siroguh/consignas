use app::actions::ingestion::receive;
use app::actions::ingestion_processing;
use app::actions::sensor_imports::{self, AssignmentImport};
use app::actions::sensor_mappings::{self, Certainty, Interval, Revision};
use laravel::db;
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

fn snapshot() -> AssignmentImport {
    serde_json::from_str(include_str!("../database/imports/previous_sensor_assignments.json")).unwrap()
}

async fn source() -> laravel::Result<i64> {
    let key = str::uuid();
    Ok(
        db::query!("INSERT INTO sources (installation_key, name) VALUES ({key}, 'Home Assistant') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap(),
    )
}

async fn actor() -> laravel::Result<i64> {
    Ok(
        db::query!("INSERT INTO actors(kind, label) VALUES ('person', 'Catalogue migration') RETURNING id")
            .insert_returning_id()
            .await?
            .unwrap(),
    )
}

async fn chamber(code: &str) -> laravel::Result<i64> {
    Ok(db::query!("SELECT id FROM chambers WHERE code = {code}")
        .scalar::<i64>()
        .await?
        .unwrap())
}

async fn sensor(source: i64, entity: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM sensors WHERE source_id = {source} AND entity_key = {entity}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

fn revision(chamber: i64, expected_revision: i32) -> Revision {
    Revision {
        command_id: str::uuid(),
        expected_revision,
        reason: "Correct the recorded sensor location".into(),
        intervals: vec![Interval {
            chamber_id: chamber,
            starts_at: "2026-12-07T10:00:00Z".parse().unwrap(),
            ends_at: None,
            position: 1,
            certainty: Certainty::Confirmed,
            evidence_note: "Installation record checked by the responsible operator".into(),
        }],
    }
}

async fn observation(source: i64, entity: &str, timestamp: &str) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO source_epochs(source_id, epoch_key, identity_contract)
         VALUES ({source}, 'mapping-tests', '{{}}'::jsonb) ON CONFLICT (source_id, epoch_key) DO NOTHING"
    )
    .insert()
    .await?;
    let key = str::uuid().to_string();
    let payload = serde_json::to_vec(&json!({
        "protocol_version": "1", "batch_key": key, "epoch_key": "mapping-tests", "lane": "live",
        "items": [{"entity_key": entity, "namespace": "ha-report-v1", "event_key": key,
            "state": "5", "unit": "°C", "timestamp": timestamp}],
    }))?;
    receive(source, &payload).await?;
    ingestion_processing::run(1).await?;
    Ok(db::query!(
        "SELECT o.id FROM observation_versions o JOIN readings r ON r.id = o.reading_id
         WHERE r.source_id = {source} AND r.source_event_key = {key}"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

#[laravel::test]
async fn a_fresh_installation_has_locations_but_no_sensor_configuration(app: Application) -> laravel::Result<()> {
    app.assert_database_count("chambers", 38).await;
    app.assert_database_count("sensors", 0).await;
    app.assert_database_count("sensor_mapping_revisions", 0).await;
    let archived = db::query!("SELECT count(*) FROM chambers WHERE archived_at IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(archived, Some(11));
    app.assert_database_has(
        "chambers",
        json!({
            "code": "villarroya-01-01-108", "name": "108 Producto terminado", "kind": "storage", "archived_at": null,
        }),
    )
    .await;
    app.assert_database_has("chambers", json!({"code": "finalizado", "kind": "terminal"}))
        .await;
    app.assert_database_has(
        "chambers",
        json!({"code": "villarroya-01-01-103", "name": "103 Postsalado/Secado"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn the_import_preserves_all_36_assignments_including_four_entities_in_413(
    app: Application,
) -> laravel::Result<()> {
    let (source, actor) = (source().await?, actor().await?);
    let input = snapshot();
    let revisions = sensor_imports::import(source, actor, &input).await?;
    assert_eq!(revisions.len(), 36);
    assert_eq!(sensor_imports::import(source, actor, &input).await?, revisions);
    app.assert_database_count("sensors", 36).await;
    app.assert_database_count("sensor_mapping_revisions", 36).await;
    app.assert_database_count("sensor_mapping_intervals", 36).await;
    app.assert_database_count("work_requests", 36).await;
    let locations = db::query!("SELECT count(DISTINCT chamber_id) FROM sensor_mapping_intervals")
        .scalar::<i64>()
        .await?;
    assert_eq!(locations, Some(17));
    let big_chamber = chamber("villarroya-01-01-413").await?;
    let entities = db::query!(
        "SELECT s.entity_key FROM sensor_mapping_intervals i
         JOIN sensor_mapping_revisions m ON m.id = i.revision_id JOIN sensors s ON s.id = m.sensor_id
         WHERE i.chamber_id = {big_chamber} ORDER BY s.entity_key"
    )
    .select_as::<String>()
    .await?;
    assert_eq!(
        entities,
        [
            "sensor.camara_413_1_humidity",
            "sensor.camara_413_1_temperature",
            "sensor.camara_413_2_humidity",
            "sensor.camara_413_2_temperature"
        ]
    );
    let sensor = sensor(source, "sensor.camara_102_temperature").await?;
    let beginning = db::query!(
        "SELECT i.starts_at FROM sensor_mapping_intervals i JOIN sensor_mapping_revisions m ON m.id = i.revision_id
         WHERE m.sensor_id = {sensor}"
    )
    .scalar::<Timestamp>()
    .await?
    .unwrap();
    assert_eq!(beginning.as_millisecond(), 1796666052118);
    app.assert_database_has("sensor_mapping_revisions", json!({"actor_id": actor}))
        .await;
    app.assert_database_has(
        "sensor_mapping_intervals",
        json!({"certainty": "recorded", "position": 2}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn import_retries_cannot_undo_a_later_reassignment(app: Application) -> laravel::Result<()> {
    let (source, actor) = (source().await?, actor().await?);
    let input = snapshot();
    let originals = sensor_imports::import(source, actor, &input).await?;
    let sensor = sensor(source, "sensor.camara_102_temperature").await?;
    let target = chamber("villarroya-01-01-104").await?;
    let correction = revision(target, 1);
    let corrected = sensor_mappings::publish(sensor, actor, &correction).await?;
    assert_eq!(sensor_mappings::publish(sensor, actor, &correction).await?, corrected);
    assert_eq!(sensor_imports::import(source, actor, &input).await?, originals);
    app.assert_database_count("sensor_mapping_revisions", 37).await;
    app.assert_database_count("work_requests", 37).await;
    let mut contradictory = correction.clone();
    contradictory.reason = "Different content with an already used command ID".into();
    assert!(sensor_mappings::publish(sensor, actor, &contradictory).await.is_err());
    let stale = revision(target, 1);
    assert!(sensor_mappings::publish(sensor, actor, &stale).await.is_err());
    app.assert_database_count("sensor_mapping_revisions", 37).await;
    Ok(())
}

#[laravel::test]
async fn a_late_reading_uses_observed_time_and_a_pinned_mapping_revision(app: Application) -> laravel::Result<()> {
    let (source, actor) = (source().await?, actor().await?);
    let mut input = snapshot();
    input.assignments.truncate(1);
    let old = sensor_imports::import(source, actor, &input).await?[0];
    let entity = &input.assignments[0].entity_key;
    let sensor = sensor(source, entity).await?;
    let first = chamber("villarroya-01-01-102").await?;
    let second = chamber("villarroya-01-01-104").await?;
    let mut correction = revision(first, 1);
    correction.intervals[0].ends_at = Some("2026-12-08T12:00:00Z".parse()?);
    correction.intervals.push(Interval {
        chamber_id: second,
        starts_at: "2026-12-08T12:00:00Z".parse()?,
        ends_at: None,
        position: 3,
        certainty: Certainty::Confirmed,
        evidence_note: "Recorded relocation".into(),
    });
    let corrected = sensor_mappings::publish(sensor, actor, &correction).await?;
    app.travel(7.days());
    let before = observation(source, entity, "2026-12-08T11:59:59.999999Z").await?;
    let boundary = observation(source, entity, "2026-12-08T12:00:00Z").await?;
    let unknown = observation(source, entity, "not a timestamp").await?;
    let earlier = observation(source, entity, "2026-01-01T10:00:00Z").await?;
    assert_eq!(
        sensor_mappings::locate(before, corrected).await?.chamber_id,
        Some(first)
    );
    assert_eq!(
        sensor_mappings::locate(boundary, corrected).await?.chamber_id,
        Some(second)
    );
    assert_eq!(sensor_mappings::locate(boundary, old).await?.chamber_id, Some(first));
    assert_eq!(sensor_mappings::locate(boundary, corrected).await?.position, Some(3));
    assert!(sensor_mappings::locate(unknown, corrected).await?.chamber_id.is_none());
    assert_eq!(sensor_mappings::locate(earlier, old).await?.chamber_id, Some(first));
    assert!(sensor_mappings::locate(earlier, corrected).await?.chamber_id.is_none());
    let empty = Revision {
        command_id: str::uuid(),
        expected_revision: 2,
        reason: "Location evidence withdrawn".into(),
        intervals: vec![],
    };
    let withdrawn = sensor_mappings::publish(sensor, actor, &empty).await?;
    assert!(sensor_mappings::locate(boundary, withdrawn).await?.chamber_id.is_none());
    assert_eq!(
        sensor_mappings::locate(boundary, corrected).await?.chamber_id,
        Some(second)
    );
    Ok(())
}

#[laravel::test]
async fn invalid_imports_roll_back_every_sensor_mapping_and_invalidation(app: Application) -> laravel::Result<()> {
    let (source, actor) = (source().await?, actor().await?);
    let mut input = snapshot();
    input.assignments.last_mut().unwrap().chamber_code = "missing-location".into();
    assert!(sensor_imports::import(source, actor, &input).await.is_err());
    app.assert_database_count("sensors", 0).await;
    app.assert_database_count("sensor_mapping_revisions", 0).await;
    app.assert_database_count("work_requests", 0).await;
    let mut duplicate = snapshot();
    duplicate.assignments.push(duplicate.assignments[0].clone());
    assert!(sensor_imports::import(source, actor, &duplicate).await.is_err());
    app.assert_database_count("sensors", 0).await;
    Ok(())
}

#[laravel::test]
async fn overlaps_terminal_locations_and_cross_source_maps_are_rejected(app: Application) -> laravel::Result<()> {
    let (first_source, second_source, actor) = (source().await?, source().await?, actor().await?);
    let mut input = snapshot();
    input.assignments.truncate(1);
    sensor_imports::import(first_source, actor, &input).await?;
    let other_map = sensor_imports::import(second_source, actor, &input).await?[0];
    let entity = &input.assignments[0].entity_key;
    let sensor = sensor(first_source, entity).await?;
    let target = chamber("villarroya-01-01-104").await?;
    let mut overlapping = revision(target, 1);
    overlapping.intervals.push(overlapping.intervals[0].clone());
    assert!(sensor_mappings::publish(sensor, actor, &overlapping).await.is_err());
    let terminal = revision(chamber("finalizado").await?, 1);
    assert!(sensor_mappings::publish(sensor, actor, &terminal).await.is_err());
    let observation = observation(first_source, entity, "2026-12-08T12:00:00Z").await?;
    assert!(sensor_mappings::locate(observation, other_map).await.is_err());
    app.assert_database_count("sensor_mapping_revisions", 2).await;
    Ok(())
}

#[laravel::test]
async fn sealed_maps_cannot_be_changed_extended_or_committed_unfinished(app: Application) -> laravel::Result<()> {
    let (source, actor) = (source().await?, actor().await?);
    let mut input = snapshot();
    input.assignments.truncate(1);
    let mapping = sensor_imports::import(source, actor, &input).await?[0];
    let changed: laravel::Result<()> = db::transaction(async |_| {
        db::query!("UPDATE sensor_mapping_intervals SET position = 9 WHERE revision_id = {mapping}")
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(changed.is_err());
    let extended: laravel::Result<()> = db::transaction(async |_| {
        db::query!(
            "INSERT INTO sensor_mapping_intervals(revision_id, chamber_id, starts_at, position, certainty, evidence_note)
             SELECT revision_id, chamber_id, '2027-01-01T00:00:00Z', 2, certainty, evidence_note
             FROM sensor_mapping_intervals WHERE revision_id = {mapping}"
        ).insert().await?;
        Ok(())
    }).await;
    assert!(extended.is_err());
    let unfinished: laravel::Result<()> = db::transaction(async |_| {
        let command = str::uuid();
        db::query!(
            "INSERT INTO sensor_mapping_revisions(sensor_id, revision, previous_id, command_id, command_payload, actor_id, recorded_at, reason)
             SELECT sensor_id, 2, id, {command}, '{{}}'::jsonb, actor_id, recorded_at, 'Unfinished correction'
             FROM sensor_mapping_revisions WHERE id = {mapping}"
        ).insert().await?;
        db::query!("SET CONSTRAINTS ALL IMMEDIATE").unprepared().await?;
        Ok(())
    }).await;
    assert!(unfinished.is_err());
    app.assert_database_count("sensor_mapping_revisions", 1).await;
    app.assert_database_count("work_requests", 1).await;
    Ok(())
}
