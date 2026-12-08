<p align="center"><a href="https://laravel.com" target="_blank"><img src="https://raw.githubusercontent.com/laravel/art/master/logo-lockup/5%20SVG/2%20CMYK/1%20Full%20Color/laravel-logolockup-cmyk-red.svg" width="400" alt="Laravel Logo"></a></p>

## Project database

This application uses PostgreSQL: Docker for local development and Neon for production.

For development, set `DEV_DB_PASSWORD` and `DATABASE_URL=postgres://registros_camaras2:<password>@127.0.0.1:55432/registros_camaras2` in `.env`, then run:

```sh
docker compose up -d --wait database
cargo run -- migrate
```

Docker stores the database in the `registros-camaras2_database` named volume and exposes it only on `127.0.0.1:55432`. `docker compose stop` stops the server while retaining data; `docker compose up -d --wait database` starts it again. Keep `DB_CONNECTION=postgres`. Credentials belong in the environment, not source control. For Neon, supply its connection URL and TLS options through `DATABASE_URL`; the application has no hardcoded local connection fallback.

The [database specification (Spanish)](docs/database-plan.es.md) defines the business rules, table inventory, open business decisions, and acceptance criteria. Run database tests with `DATABASE_URL` pointing to an isolated test server whose user can create test database copies.

## Home Assistant ingestion

The selected design uses a lightweight custom Home Assistant integration for durable capture and delivery, supported by the official API for available history. The [capture integration and installation guide](integrations/home_assistant/README.md) live in `integrations/home_assistant/`. It includes UI configuration, local SQLite custody, retries, diagnostics and an installable ZIP builder.

The receiver is available at `POST /api/ingestion/batches`; the authenticated pairing catalogue is `GET /api/ingestion/source`. Enroll the source, epoch and sensors with `cargo run -- ingestion:enroll source.json` (JSON format in the integration guide), then configure `HA_INGEST_SOURCE_ID` and `HA_INGEST_TOKEN_SHA256` (the hexadecimal SHA-256 digest of a random bearer token of at least 32 characters). Without valid configuration the receiver denies access. The initial configuration authorizes one source; the request body cannot select another. Use HTTPS when connecting the adapter.

The [version 1 contract](docs/database-plan.es.md#contrato-del-receptor--versión-1) defines the body, exact-byte retries, receipt checks, quarantine and conflict handling. A successful response confirms committed custody, including durable pending work, rather than completed processing. `tests/ingestion_batches.rs` exercises the HTTP receiver with PostgreSQL.

`cargo run -- ingestion:process --limit 100` interprets pending reports into immutable `observation_versions`, using exact decimals and preserving unknown, unavailable and invalid states. Its database leases recover abandoned work and prevent stale workers from publishing. The same command is registered every minute in the application schedule; automatic processing requires Laravel's scheduler to be running. Quarantined items remain blocked for review. A numeric interpretation is not a compliance result or a resolution of conflicting evidence.

## Locations and sensor assignments

Database migrations create the fixed location catalogue, retaining its original codes, names, location types and out-of-use status. `Finalizado` is a terminal destination; `108 Producto terminado` is storage. Sensor assignments are independent configuration and are not seeded by migrations.

To import the previous application's exported assignments into an enrolled Home Assistant source:

```sh
cargo run -- sensors:import database/imports/previous_sensor_assignments.json <source-id> --actor <audit-actor-id>
```

The import is transactional and repeatable. It preserves every sensor entity and position, records provenance, and rejects incompatible existing configuration. Repeating the original import preserves later assignment corrections. Assignment intervals begin at the previous application's recorded `starts_at`, not its `history_from = 0`; that configuration timestamp does not certify a physical installation date.

Each correction publishes a complete, immutable mapping revision and creates durable recalculation work in the same transaction. Reading attribution uses the observation timestamp and an explicitly selected mapping revision, with half-open intervals `[starts_at, ends_at)`. Missing timestamps and gaps yield an unknown location.

## Catalogue API

Send `Accept: application/json` and `Authorization: Bearer <token>`. Management credentials are separate from Home Assistant's ingestion credential. Issue one for an existing audit actor with `cargo run -- api:token <actor-id> <name>`; add `--write` for sensor and mapping changes, `--plans` for plan creation/publication, and `--days <1–365>` to change the default 30-day lifetime. These write permissions are independent; existing catalogue credentials do not gain plan-write permission. The command displays the token once; the database stores only its SHA-256 digest. Revoke it with `cargo run -- api:revoke-token <token-id>`.

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/chambers` | Locations; `include_archived`, `page`, `per_page` (maximum 100) |
| GET | `/api/chambers/{chamber}` | Location details, including archived locations |
| GET | `/api/chambers/{chamber}/sensors?at=<RFC3339>` | Assignments at the required instant using the latest mapping revisions; includes revision IDs and certainty; `after`, `limit` (maximum 100), `include_archived` |
| GET | `/api/sensors` | Sensor catalogue; `source_id`, `include_archived`, `page`, `per_page` |
| POST | `/api/sensors` | Register a sensor against an existing active source |
| GET | `/api/sensors/{sensor}` | Sensor details and latest mapping revision number |
| PATCH | `/api/sensors/{sensor}` | Change the display name with an expected catalogue revision |
| POST | `/api/sensors/{sensor}/archive` | Archive a sensor without deleting readings or mappings |
| DELETE | `/api/sensors/{sensor}/archive` | Reactivate an archived sensor whose source is active |
| GET | `/api/sensors/{sensor}/changes` | Immutable catalogue changes; `before` revision number and `limit` |
| GET | `/api/sensors/{sensor}/readings` | Evidence variants and their latest interpretations; required `received_from`, `received_to`, optional `after` variant ID and `limit` |
| GET | `/api/sensors/{sensor}/processing` | Counts of readings, variants, interpreted variants and batches by processing state |
| GET | `/api/sources` | Sources available for sensor registration; `include_archived`, `page`, `per_page` |
| GET | `/api/sources/{source}/processing` | Source-wide batch states, quarantined items and batch-key conflicts |
| GET | `/api/sensors/{sensor}/mappings` | Revision history, newest first; `before` revision number and `limit` |
| GET | `/api/sensors/{sensor}/mappings/{revision}` | Complete immutable mapping by revision number within that sensor |
| POST | `/api/sensors/{sensor}/mappings` | Publish a complete replacement mapping with a write-enabled credential |

For example, publishing a mapping uses this body (IDs refer to this application's catalogue):

```json
{
  "command_id": "c8ee16c2-7d35-4f4c-9e87-09f398e2973b",
  "expected_revision": 1,
  "reason": "Correct the recorded sensor location",
  "intervals": [{
    "chamber_id": 5,
    "starts_at": "2026-12-08T10:00:00Z",
    "ends_at": null,
    "position": 1,
    "certainty": "confirmed",
    "evidence_note": "Installation record checked"
  }]
}
```

The actor comes from the credential, never the request body. Include every interval that should remain in the new revision; an empty list withdraws location attribution while preserving older revisions. `certainty` accepts `recorded`, `confirmed` or `uncertain`. A sensor's intervals cannot overlap; multiple sensors may share a chamber. Identical retries return the original revision with `200`; reused commands with different content or stale expected revisions return `409`. Authentication failures return `401`, missing write permission `403`, missing records `404`, and invalid bodies `422`. A missing or invalid required `at` query returns `400`. Cursor lists return `next_after` or `next_before`, with `null` at the end; pagination does not freeze a multi-request snapshot.

Sensor registration accepts `command_id` (UUID), `source_id`, `entity_key`, `metric` (`temperature` or `humidity`), `name` and `reason`. Renaming accepts `command_id`, `expected_revision`, `name` and `reason`; archive/reactivation accepts those fields except `name`. These mutations require a write-enabled credential and return a sensor snapshot with `200`. The expected revision is the sensor's `catalogue_revision`, independent of its mapping revision. Source, entity identity and metric cannot be rewritten. Repeating an original command returns its original snapshot, even after later changes; a different command targeting an already registered entity or an incompatible current state returns `409`. Change history preserves before/after snapshots with actor, timestamp and reason.

Reading queries use a half-open **reception-time** window `[received_from, received_to)`, supplied as RFC3339 timestamps at microsecond precision, so reports with unusable sensor timestamps remain visible. Invalid or reversed windows return `400`; `limit` defaults to 50 and is capped at 100. Each row represents one retained variant, including original state/unit/timestamp, identity, hash, conflict indication and latest observation. Decimal values in observations are JSON strings. A missing observation means no interpretation has been published for that variant. `first_batch_processing` describes the batch that first held that variant, not the status of every later retransmission or compliance evaluation. Sensor processing counts only batches with identified readings for that sensor; source processing also reports unattributed quarantine. Neither transport nor interpretation counts establish historical coverage or healthy sensors.

## Observation corrections and report identity review

These operations require a credential with `can_write_catalogue`; reads use the usual API read permission. The actor is always taken from that credential. They append attributed evidence and invalidate deviation calculations in the same transaction. Custody receipts, report identities, raw payloads and earlier interpretations remain immutable.

| Method | Path | Purpose |
|---|---|---|
| POST | `/api/reading-variants/{variant}/observations` | Publish a complete corrected interpretation |
| GET | `/api/reading-variants/{variant}/observations?before=…&limit=50` | Interpretation history, newest revision first |
| GET | `/api/reading-variants/{variant}/observations/{revision}` | Exact immutable interpretation |
| POST | `/api/sensors/{sensor}/identity-resolutions` | Declare or revoke an explicitly evidenced equivalence |
| GET | `/api/sensors/{sensor}/identity-resolutions?reading_id=…&before=…&limit=50` | Resolution history, newest ID first, with current applicability |
| GET | `/api/report-identity-resolutions/{resolution}` | Exact immutable decision |

Example observation correction:

```json
{
  "command_id": "dd829d36-96a1-4e97-8b10-a916859f7803",
  "expected_revision": 1,
  "reason": "Correct the interpretation using the original sensor record",
  "interpretation": {
    "value_status": "numeric",
    "numeric_value": "5.25",
    "unit": "°C",
    "observed_at": "2026-12-08T09:00:00Z",
    "parse_error": null,
    "quality": "recorded",
    "excluded": false
  }
}
```

The initial interpretation is revision 1. A correction requires it to exist and uses its latest revision as `expected_revision`. `numeric_value` is an exact decimal string, present only for `numeric`; other statuses are `unknown`, `unavailable` and `invalid`. Only `invalid` requires a nonempty `parse_error`. An unknown timestamp is `null`; known timestamps must have microsecond precision. A correction supplies the complete interpretation, so omitted nullable fields become null. Units are recorded explicitly, without automatic conversion. Quality is `recorded` or `disputed`; neither numeric parsing nor `recorded` bypasses unit, timestamp or conflict checks.

An excluded variant stops contributing a reading or interrupting a preceding usable reading; it cannot extend that preceding reading beyond its one-hour expiry. Disputed, non-excluded observations contribute missing coverage. Multiple non-excluded variants of one identity remain conflicting, even when their interpreted numbers happen to agree. Resolving that conflict requires explicitly excluding the rejected variants. A later correction can restore an excluded variant. New variants remain independently reviewable.

Example identity resolution (the pair is ordered by reading ID, which has no temporal meaning):

```json
{
  "command_id": "269a27a9-a66c-4a2d-b27d-13440d31d94d",
  "left_reading_id": 120,
  "right_reading_id": 148,
  "expected_revision": 0,
  "expected_left_variant_count": 1,
  "expected_right_variant_count": 1,
  "decision": "equivalent",
  "canonical_reading_id": 120,
  "reason": "Reconcile live and recovered delivery",
  "evidence": "Capture journal identifies both deliveries as the same original report"
}
```

Both readings must belong to this sensor. `canonical_reading_id` explicitly selects the representative, without changing its observations or granting usable quality. The other reading remains in custody and in calculation references but does not independently supply coverage. Equivalences can form chains with one unambiguous representative; cycles and multiple outgoing choices are rejected. Revoking a pair requires its latest expected revision, `decision: "revoked"` and `canonical_reading_id: null`; it restores separate evaluation unless another retained equivalence still links those reports. No equivalence is inferred from matching time/value.

Read `variant_count` from the sensor readings endpoint before publishing. The counts bind the decision to reviewed evidence. An exact retransmission does not change them; a new variant at either endpoint suspends that pair's applicability until it is explicitly reviewed again. History distinguishes `is_current` from `applicable`. Identity review is independent of later observation interpretation; the chosen representative still undergoes all coverage checks.

Sensor readings accept an optional `reading_id` filter within their reception-time window. `conflicted` describes retained custody variants; `effective_conflicted` describes the remaining non-excluded variants. The response includes current quality/exclusion, attribution and the outgoing identity decision, if any.

Stale revisions or variant counts return `409`; invalid decisions/interpretations return `422`. Retrying the same command returns the original immutable response, even after later revisions. Observation keys are scoped to a variant; identity-resolution keys to a sensor. Reusing a key with a different normalized payload or actor returns `409`.

Coverage exposes `retained_evidence` and `identity_resolution_ids`, including excluded, relocated and linked evidence needed to justify the result. A coverage calculation is bounded to 10,000 retained variants; related identity evidence counts toward that bound. The evaluation worker partitions time windows when possible. Sealed calculations pin typed observation and identity-resolution references; changed inputs fence stale workers and recalculate affected history without erasing prior calculations or human incident actions. Policy versions are `observed-time-one-hour-reviewed-evidence-v2` and `natural-plan-all-sensors-reviewed-evidence-v2`.

## Versioned lot profiles and origin dates

Lot reads return the current `code`, `created_on`, `revision` (zero for the original reception) and nullable `revision_id`. The original `lots` record and reception receipt remain immutable. Profile corrections edit the code and origin date; quantities and units remain part of the production evidence.

| Method | Path | Purpose |
|---|---|---|
| POST | `/api/lots/{lot}/revisions` | Correct the lot profile; requires production-write permission |
| GET | `/api/lots/{lot}/revisions?before=…&limit=50` | Immutable revisions, newest first, including original revision zero |
| GET | `/api/lots/{lot}/revisions/{revision}` | Exact historical profile, attribution and original receipt |

Example body, using revisions from the current lot and `/api/lots/{lot}/route`:

```json
{
  "command_id": "bf294acc-7869-4ad0-9f7f-ef1f60f4d18e",
  "expected_revision": 0,
  "expected_route_revision": 3,
  "code": "LOT-2026-1201",
  "created_on": "2026-12-01",
  "reason": "Correct the origin date from the reception document",
  "reference_choices": []
}
```

The origin date must be a valid calendar date, no later than the original reception or today in Europe/Madrid. The complete profile includes both `code` and `created_on`; unit/quantity changes and actor fields are rejected. The actor comes from the credential. Missing/stale expected revisions return `409`; invalid profiles return `422`. Identical command retries return the original receipt, including after subsequent corrections. The route token advances for profile corrections as well as movements, so prepared movement corrections detect intervening age changes.

Publication locks the lot and affected chambers, appends the profile revision, reselects governing lots and records current setpoints atomically. Where several oldest remaining lots tie and the existing reference is no longer eligible, `reference_choices` supplies `{ "chamber_id": …, "lot_id": … }`; ambiguity rejects the whole correction. Original day-based movements and previously recorded setpoints retain their evidence. Current controls reflect the correction on its registration day.

Active manual overrides end when the governing lot or its natural stage changes. If the same lot remains in the same stage, the override keeps its limits and its next deadline follows the corrected calendar. A new setpoint-history entry records that deadline: the manual's original `next_stage_on` remains intact. Manual history exposes `effective_next_stage_on` and `calendar_history_id`. Expirations already reached before correction are recorded first and never resurrected by a younger corrected age or an old retry. The final stage still has no scheduled next-stage deadline.

Corrections invalidate historical condition calculations, including former chambers of finished lots. New calculations pin exact lot revisions alongside plan, sensor and movement evidence; retractions preserve original calculations and human actions. The lot trace includes correction commands even when the lot has no remaining occupants.

## Corrections with downstream movements

`GET /api/lots/{lot}/route` returns the complete effective movement graph, its `route_revision`, each movement's current revision/input, and output portions labelled `moved`, `remainder` or `restored`. It requires a management token. The revision is an optimistic-concurrency token, not physical movement order. Routes exceeding 1000 movements return `422` rather than a truncated candidate.

`POST /api/movements/{movement}/revisions` requires production-write permission and accepts `command_id`, `expected_revision`, `status`, `destination_id`, `quantity`, `occurred_on` and `reason`. A `corrected` movement requires a destination and positive exact decimal quantity; `cancelled` requires both to be null. The movement ID always identifies the original movement, even after several corrections.

When a movement has descendants, include the `expected_route_revision` obtained from the route endpoint. Missing/stale route tokens return `409`; they prevent a correction prepared against an older route from silently including new movements. All affected descendants are rebuilt transactionally with their existing definitions unless overridden in `descendants`. Each override includes its original `movement_id`, `expected_revision`, a complete `definition`, and an optional `input` naming an affected movement and output branch:

```json
{
  "command_id": "ec8ecbef-0ac8-4d60-9283-4f20bc186af0",
  "expected_revision": 0,
  "expected_route_revision": 3,
  "status": "cancelled",
  "destination_id": null,
  "quantity": null,
  "occurred_on": "2026-12-08",
  "reason": "Correct the transfer and its downstream provenance",
  "descendants": [{
    "movement_id": 102,
    "expected_revision": 0,
    "definition": {
      "status": "corrected",
      "destination_id": 38,
      "quantity": "4",
      "occurred_on": "2026-12-08"
    },
    "input": {"movement_id": 101, "branch": "restored"}
  }]
}
```

The example assumes movement `101` is the correction target; all IDs and revisions must come from the actual catalogue and route. An omitted/null descendant `input` retains its existing parent branch. If that branch disappears, specify its replacement explicitly. Two movements cannot consume the same branch; a second movement can instead consume the first one's remainder. There is no automatic merging, FIFO allocation or inferred cross-lot provenance. Cycles, unrelated movements, insufficient quantities, invalid destinations and dates preceding the input's creation reject the entire transaction with `422`. Descendant overrides are limited to 999; correction currently supports lot routes of at most 1000 movements.

The receipt includes `replayed_movements`, their new revisions and labelled output IDs, a shared `root_command_id`, updated current setpoints and the resulting `route_revision`. Intermediate output IDs may already have been consumed by a rebuilt descendant; use `/lots/{lot}/portions` for current leaves. Identical command retries return the original receipt. Original commands, portions, receipts and revisions remain immutable. PostgreSQL also validates that the complete effective graph conserves quantity and provenance; a partial reconstruction cannot commit.

All affected chambers are locked in a fixed order. Optional `reference_choices` selects a reference lot where the oldest remaining dates tie. Current controls are synchronized as of today; previously recorded setpoints retain their original evidence. Historical condition evaluation uses the corrected day-based stays and records new calculations/retractions while preserving original incidents and human actions.

## Sensor coverage and continuous deviations

Both endpoints require a management bearer token and a half-open **observed-time** window `from`/`to` (RFC3339, microsecond precision, past dates, at most 31 days and 10,000 reports).

- `GET /api/sensors/{sensor}/coverage?from=…&to=…` returns actual coverage, gaps, reasons and original reading/variant/observation references. A reading expires after one elapsed hour; an unusable report interrupts coverage immediately.
- `GET /api/sensors/{sensor}/deviations?from=…&to=…&minimum=4&maximum=8` evaluates inclusive limits. Optional `duration_hours` defaults to `8`; it accepts positive exact decimal hours representable in whole microseconds. The threshold is reached at equality. Temperature limits are Celsius, humidity limits are relative humidity percent.

The continuous evaluator counts missing coverage as outside-range time and joins it to adjacent measured deviations. Only a usable in-range reading resets the continuous clock. It reports measured and assumed durations separately and retains the underlying coverage evidence; it never creates synthetic readings. `intervals[].coverage_interval` indexes the corresponding coverage interval. All outside-range episodes are returned, including those below threshold; `threshold_reached_at` is null until their duration reaches the threshold.

Results describe only the requested sensor window, with `left_censored`/`right_censored` indicating episodes touching its boundaries. A window boundary does not assert the physical beginning or end of an episode. Queries recalculate using the latest observation corrections and late reports. This read-only endpoint does not select a lot's plan, create incident records, or evaluate cumulative rules.

## Automatic production-condition incidents

Home Assistant recovery now publishes sealed Recorder pages and capture events through `/api/ingestion/history-pages` and `/api/ingestion/capture-events`. Local page bytes and scan checkpoints commit together; the backend commits pages, readings and remote checkpoints before acknowledging custody. Exact retransmissions return the original receipt; conflicting bytes remain recorded. Source processing status includes the latest historical checkpoints and capture event. See `integrations/home_assistant/README.md` for limits and the opt-in PostgreSQL/HTTP end-to-end test.

### Container deployment

`Dockerfile` builds release-mode Rust and the starter assets, then runs as an unprivileged user. `compose.production.yaml` uses an external PostgreSQL URL, a one-shot forward migration, an API process and a scheduler. Each process has a five-connection database pool. Configure the required environment variables with the deployment's secret store, including an independent `APP_KEY` and the ingestion token's SHA-256 digest. The plaintext ingestion token belongs in Home Assistant, not the image.

```sh
docker compose -f compose.production.yaml build
docker compose -f compose.production.yaml up -d
```

The API binds to loopback port 8000 by default; put the deployment's HTTPS reverse proxy in front of it and point health checks at `/up`. `API_BIND` changes the bind address/port. `storage` is a persistent volume. PostgreSQL backups and restore testing belong to the external database deployment; custody acknowledgements do not protect against a later database rollback. Existing installations must run the new migrations before activating integration version 0.2.0.

The scheduler runs `deviations:process --limit 100` every minute. It evaluates each lot against its natural stage in each chamber, including the latest corrected portion movements and dated sensor/plan assignments. Continuous rules use elapsed outside-range time; cumulative rules use a trailing sliding window. Both include missing coverage, and all mapped sensors must comply. A manual setpoint does not replace a lot's natural requirement.

If stage `rules` are omitted on publication, both metrics receive a continuous rule with an eight-hour duration and zero additional margins. Explicit rules remain authoritative and are versioned with the plan. Durations/windows must be positive exact decimal hours representable as signed 64-bit whole microseconds.

Production attribution uses declared dates with Madrid-midnight boundaries, explicitly labelled `declared-day-midnight-Europe/Madrid` in the evidence. Sensor evidence retains original observed timestamps. Partial splits in the same chamber retain continuity; another rule or a discontinuous stay starts a separate calculation. Different sensors or concurrent portions do not multiply elapsed time.

Each calculation stores sealed evidence, typed references to original inputs and exact threshold/recovery timestamps. New reports, interpretation corrections, mappings, plan assignments and movements invalidate calculations transactionally. A durable per-chamber lease coordinates workers; generation checks reject stale calculations, and expired workers cannot overwrite their replacements. Occupied chambers are revisited during silence. Failed evaluations remain retryable and expose `last_error` in their processing state.

- `GET /api/incidents` and `GET /api/lots/{lot}/incidents` include the generated incidents.
- `GET /api/incidents/{incident}` includes its deviation result, calculation IDs and split/merge links.
- `GET /api/incidents/{incident}/revisions` preserves previous facts and management revisions.
- `GET /api/chambers/{chamber}/deviation-runs?before=…&limit=20` lists calculation metadata and processing state.
- `GET /api/deviation-runs/{run}` returns the sealed calculation, including all evaluated intervals, rule versions, affected portions and source evidence.

Recovery ends the detected fact while retaining its management state, responsible person and actions. Late data can supersede an earlier result without deleting it. Split/merged episodes receive explicit links and retain human actions on their original incident. `recalculation_run_id` identifies the calculation causing a revision, including retractions whose `deviation_run_id` still identifies the original evidence.

## Plans API

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/plans` | Plan catalogue; `include_archived`, `page`, `per_page` (maximum 100) |
| POST | `/api/plans` | Create a plan identity with `command_id`, unique `code`, `name` and `reason` |
| GET | `/api/plans/{plan}` | Plan identity and `current_revision` (zero before first publication) |
| GET | `/api/plans/{plan}/versions` | Published versions, newest first; `before` revision and `limit` (maximum 100) |
| GET | `/api/plans/{plan}/versions/{revision}` | Complete immutable publication, including ordered stages and rules |
| POST | `/api/plans/{plan}/versions` | Publish a complete version using `expected_revision` |

Creation and publication require `--plans`; any valid management credential may read. Both writes return `200`, including identical command retries. Reusing a command with different content or actor, reusing a plan code, publishing to an archived plan, or publishing against a stale revision returns `409`. Invalid definitions return `422`, with field errors for stage and rule validation. Each publication stores its predecessor, author, timestamps and reason. A version is visible only after its complete transaction commits. Published stages/rules cannot be changed or deleted; corrections publish a new complete version. Publishing a version defines the plan; assigning it to chambers requires an explicit chamber calendar revision.

Example publication for an existing plan:

```json
{
  "command_id": "ea157d54-a601-488c-9afd-4d4a961f9823",
  "expected_revision": 0,
  "title": "Maduración",
  "reason": "Approved production specification",
  "steps": [{
    "name": "Until the lot is finished",
    "duration_days": null,
    "temperature_min": "12.0",
    "temperature_max": "18.0",
    "humidity_min": "60",
    "humidity_max": "80",
    "rules": [
      {
        "metric": "temperature",
        "mode": "continuous",
        "permitted_below": "0.5",
        "permitted_above": "1.0",
        "duration_hours": "2",
        "window_hours": null
      },
      {
        "metric": "humidity",
        "mode": "cumulative",
        "permitted_below": "3",
        "permitted_above": "5",
        "duration_hours": "2.5",
        "window_hours": "8"
      }
    ]
  }]
}
```

Array order defines stage/rule positions. A version contains 1–1000 stages, each with 2–100 rules covering both magnitudes; a magnitude may use both modes. Omitting `rules` uses the defaults described above; an explicitly empty array is invalid. All stages except the last require a positive integer `duration_days`. The final stage requires `null` and returns `end_condition: "lot_finished"`; earlier stages return `"duration_elapsed"`. Completion of a lot ends its final stage.

Limits, permitted deviations and hour durations are exact decimal **strings**, at most 80 characters, without exponent notation. Units are Celsius and relative humidity percent; deviation margins use degrees Celsius or humidity percentage points. Minimum must not exceed maximum; humidity is bounded by 0–100; permitted margins are nonnegative. Durations are positive. Continuous rules have no window; cumulative windows must be at least as long as their configured duration. The definitions preserve nominal limits separately from allowed margins. Limits are inclusive and missing coverage counts as outside-range time. Operational settings and future specialized policies are described under P5/P8 in the design document.

## Chamber plan calendars

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/chambers/{chamber}/plan?on=YYYY-MM-DD` | Assigned plan version on a date using the latest chamber calendar revision |
| GET | `/api/chambers/{chamber}/plan-revisions` | Calendar history, newest first; `before` revision and `limit` |
| GET | `/api/chambers/{chamber}/plan-revisions/{revision}` | Complete immutable chamber calendar |
| GET | `/api/chambers/{chamber}/plan-revisions/{revision}/plan?on=YYYY-MM-DD` | Assignment on a date using a pinned calendar revision |
| POST | `/api/chambers/{chamber}/plan-revisions` | Publish a complete replacement calendar; requires `--plans` |
| GET | `/api/chambers/{chamber}/plan-previews?revision=1&created_on=2026-01-01&on=2026-01-10` | Preview the natural stage for an explicitly supplied lot origin date and pinned calendar |

A calendar publication uses `command_id`, `expected_revision` (zero initially), `reason` and `intervals`. The expected revision belongs to the **chamber calendar**, not the plan definition. Each interval contains `plan_version_id` (the publication ID, not its revision number), `starts_on` and nullable `ends_on`. Example, replacing one version with another from a chosen day:

```json
{
  "command_id": "5d0c600f-c58b-46c0-a548-d900511679b7",
  "expected_revision": 1,
  "reason": "Apply the updated plan from December 10",
  "intervals": [
    {"plan_version_id": 1, "starts_on": "2026-01-01", "ends_on": "2026-12-10"},
    {"plan_version_id": 2, "starts_on": "2026-12-10", "ends_on": null}
  ]
}
```

Include the full calendar, including intervals that should remain. Ranges are half-open `[starts_on, ends_on)` in **Europe/Madrid**; a plan ending on December 10 no longer applies that day. Intervals cannot overlap and must reference published versions. Dates use years 1–9999. The terminal location cannot have a plan; archived locations and historical published definitions remain available for historical corrections. Gaps and an empty calendar yield `unassigned`, with no inferred fallback. Publishing a new plan version never silently switches a chamber. Identical retries return the original calendar; reused command content/actor or stale expected revisions return `409`. Invalid calendars return `422`. Calendar publication records durable recalculation work and synchronizes current production control transactionally. Scheduled `production:sync` and `deviations:process` commands handle subsequent control synchronization and condition evaluation.

Read responses identify the exact calendar revision, interval and plan version used. `next_assignment_boundary` is the next interval start or end in that calendar. Missing/invalid required query dates return `400`; a missing pinned revision returns `404`. The preview also requires a positive `revision`, includes exact nominal limits/rules and stage boundaries, and preserves the supplied origin date when changing plans. The origin date is **day 1**; stages advance on local calendar days, including 23/25-hour daylight-saving days. The final stage has no next stage date. A date before origin is invalid (`400`); a calculated boundary beyond the supported calendar is rejected (`422`). Previews use caller-supplied origin dates and return `basis: natural_setpoint_preview`; they do not establish actual chamber occupancy, the governing lot or a manual consigna currently applied.

## About Laravel

Laravel for Rust is a full-stack web framework built for ambitious applications. We believe building software should be a productive, rewarding experience from day one. Laravel gives you everything you need out of the box by handling the foundational pieces of modern web development, such as:

- [Simple, fast routing engine](https://laravel.com/rust/docs/routing).
- Modern frontends in React or Vue with [Inertia](https://laravel.com/rust/docs/inertia).
- Expressive [request validation](https://laravel.com/rust/docs/validation).
- Multiple back-ends for [session](https://laravel.com/rust/docs/session) and [cache](https://laravel.com/rust/docs/cache) storage.
- Expressive, intuitive [database ORM](https://laravel.com/rust/docs/models).
- Database agnostic [schema migrations](https://laravel.com/rust/docs/migrations).
- [Robust background job processing](https://laravel.com/rust/docs/queues).
- [Concurrent task management](https://laravel.com/rust/docs/tasks).
- [Durable, fault-tolerant workflows](https://laravel.com/rust/docs/workflows).
- [Real-time event broadcasting](https://laravel.com/rust/docs/broadcasting).

Laravel is accessible, powerful, and provides tools required for large, robust applications.

## Learning Laravel

Laravel for Rust has extensive and thorough [documentation](https://laravel.com/rust/docs), making it a breeze to get started with the framework. If you're new to Laravel for Rust, start with the [installation guide](https://laravel.com/rust/docs/installation).

## Code of Conduct

In order to ensure that the Laravel community is welcoming to all, please review and abide by the [Code of Conduct](https://laravel.com/docs/contributions#code-of-conduct).

## Security Vulnerabilities

Please review [our security policy](https://github.com/laravel/rust/security/policy) on how to report security vulnerabilities.

## License

Laravel for Rust is open-sourced software licensed under the [MIT license](https://opensource.org/licenses/MIT).
