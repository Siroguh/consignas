INSERT INTO alerts(incident_id, chamber_id, lot_id, scope_key, policy_version, starts_at, threshold_at, ends_at, active, withdrawn, details)
SELECT i.id, i.chamber_id, d.lot_id, d.scope_key, v.policy_version, d.starts_at, d.threshold_at, d.ends_at,
       d.active AND r.fact_status <> 'superseded', r.fact_status = 'superseded',
       d.details || jsonb_build_object('title', r.title, 'legacy_run_id', d.run_id, 'legacy_position', d.position)
FROM incidents i
JOIN LATERAL (
    SELECT * FROM incident_revisions WHERE incident_id = i.id AND sealed_at IS NOT NULL ORDER BY revision DESC LIMIT 1
) r ON true
JOIN deviation_results d ON (d.run_id, d.position) = (r.deviation_run_id, r.deviation_result_position)
JOIN deviation_runs v ON v.id = d.run_id
