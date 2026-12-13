use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE sensor_native_statistics (
        sensor_id bigint NOT NULL REFERENCES sensors(id),
        starts_at timestamptz NOT NULL,
        source_epoch_id bigint NOT NULL REFERENCES source_epochs(id),
        mean numeric NOT NULL,
        minimum numeric,
        maximum numeric,
        unit text NOT NULL CHECK (unit IN ('°C','%')),
        generated_at timestamptz NOT NULL,
        received_at timestamptz NOT NULL DEFAULT now(),
        payload_sha256 bytea NOT NULL,
        PRIMARY KEY (sensor_id,starts_at),
        CHECK (starts_at = date_bin(interval '5 minutes',starts_at,timestamptz 'epoch')),
        CHECK (starts_at + interval '5 minutes' <= generated_at),
        CHECK (minimum IS NULL OR maximum IS NULL OR minimum <= maximum)
    )",
    )
    .statement()
    .await?;
    // Keep sample-based evidence independent of time-weighted statistics.
    tx.query(
        "CREATE VIEW sensor_historical_windows AS
        SELECT w.* FROM sensor_reading_window_values w
        UNION ALL
        SELECT NULL::bigint AS id,n.sensor_id,n.starts_at,NULL::bigint AS sample_count,
            NULL::bigint AS numeric_count,NULL::numeric AS value_sum,n.minimum,n.maximum,
            NULL::timestamptz AS first_observed_at,NULL::timestamptz AS last_observed_at,
            'ha_statistics'::text AS lane,n.generated_at,1::bigint AS revision,
            n.starts_at + interval '5 minutes' AS ends_at,n.mean,NULL::bigint AS invalid_count,
            n.unit,s.source_id,s.metric
        FROM sensor_native_statistics n JOIN sensors s ON s.id=n.sensor_id
        WHERE NOT EXISTS (SELECT 1 FROM sensor_reading_windows w
            WHERE w.sensor_id=n.sensor_id AND w.starts_at=n.starts_at)",
    )
    .statement()
    .await?;
    Ok(())
}
