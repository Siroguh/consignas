import json
import time
from datetime import datetime
from decimal import Decimal
from hashlib import sha256

import pytest
from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
from homeassistant.helpers.recorder import session_scope

from custom_components.registros_camaras_v2.protocol import InvalidReceipt, encode
from custom_components.registros_camaras_v2.recovery import WindowRecovery, timestamp
from custom_components.registros_camaras_v2.windows import (
    POLICY,
    WindowStore,
    add,
)

from .conftest import BINDING, CATALOGUE


@pytest.fixture
def mock_recorder_before_hass(recorder_db_url):
    yield


def configured(spool):
    store = WindowStore(spool)
    store.configure(CATALOGUE["sensors"])
    return store


def item(key, value, at, unit="°C"):
    return key, encode(
        {
            "entity_key": "sensor.temperature",
            "timestamp": timestamp(at),
            "state": value,
            "unit": unit,
        }
    )


def receipt(delivery):
    payload = json.loads(delivery.payload)
    return {
        "protocol_version": POLICY,
        "source_id": BINDING.source_id,
        "epoch_key": BINDING.epoch_key,
        "lane": payload["lane"],
        "stored": True,
        "generated_at": payload["generated_at"],
        "window_count": len(payload["windows"]),
        "payload_sha256": sha256(delivery.payload).hexdigest(),
    }


def test_decimal_means_invalid_values_and_utc_boundaries():
    windows = {}
    for key, value, at, unit in [
        ("a", "0.1", 0, "°C"),
        ("b", "0.2", 299.999999, "°C"),
        ("c", "NaN", 20, "°C"),
        ("d", "6", 50, "F"),
        ("e", "unknown", 300, "°C"),
    ]:
        add(windows, json.loads(item(key, value, at, unit)[1]), "°C")
    first = windows[("sensor.temperature", 0)]
    assert first["sample_count"] == 4
    assert first["numeric_count"] == 2
    assert Decimal(first["value_sum"]) == Decimal("0.3")
    assert first["minimum"] == "0.1"
    assert first["maximum"] == "0.2"
    assert windows[("sensor.temperature", 300)]["numeric_count"] == 0
    assert windows[("sensor.temperature", 300)]["minimum"] is None
    assert len(windows) == 2


def test_upgrade_only_discards_confirmed_deliveries_and_keeps_staged_windows(spool):
    store = configured(spool)
    start = int(time.time() // 300) * 300 - 600
    store.append([item("a", "5", start + 1)])
    store.stage_live(start + 302)
    pending = spool.next_delivery("live_windows", time.time())
    event = spool.next_delivery("capture_event", time.time())
    with spool.connect() as db:
        db.executescript("""
            CREATE TABLE reports (id INTEGER PRIMARY KEY);
            CREATE TABLE batches (state TEXT);
            CREATE TABLE recovery_state (entity TEXT);
            ALTER TABLE outbox ADD COLUMN receipt TEXT;
            ALTER TABLE outbox ADD COLUMN acknowledged_at REAL;
            INSERT INTO batches VALUES ('acknowledged');
            INSERT INTO outbox(key,kind,state,digest)
                VALUES ('old','history_page','pending','hash');
        """)
    with pytest.raises(ValueError, match="Unconfirmed"):
        spool.open()
    with spool.connect() as db:
        db.execute("UPDATE outbox SET state='acknowledged' WHERE key='old'")
        db.execute("INSERT INTO reports VALUES (1)")
    with pytest.raises(ValueError, match="Unconfirmed"):
        spool.open()
    with spool.connect() as db:
        assert db.execute("SELECT id FROM reports").fetchone()[0] == 1
        db.execute("DELETE FROM reports")
    spool.open()
    assert spool.next_delivery("capture_event", time.time()) == event
    assert spool.next_delivery("live_windows", time.time()) == pending
    spool.acknowledge_delivery(pending, receipt(pending))
    with spool.connect() as db:
        assert not db.execute("SELECT 1 FROM outbox WHERE key='old'").fetchone()
        assert not db.execute("SELECT 1 FROM sqlite_schema WHERE name='reports'").fetchone()


def test_live_retry_and_restart_keep_exact_summary_and_bad_ack_keeps_custody(spool):
    start = int(time.time() // 300) * 300 - 600
    store = configured(spool)
    rows = [item("a", "1", start + 1), item("b", "8", start + 2)]
    store.append(rows)
    store.append(rows)
    store.stage_live(start + 302)
    first = spool.next_delivery("live_windows", time.time())
    data = json.loads(first.payload)
    assert data["windows"][0]["sample_count"] == 2
    assert data["windows"][0]["value_sum"] == "9"
    store = configured(spool)
    store.append([item("c", "3", start + 3)])
    store.stage_live(start + 303)
    assert spool.next_delivery("live_windows", time.time()).payload == first.payload
    bad = receipt(first)
    bad["payload_sha256"] = "0" * 64
    with pytest.raises(InvalidReceipt):
        spool.acknowledge_delivery(first, bad)
    assert spool.next_delivery("live_windows", time.time()).payload == first.payload
    assert spool.status()["last_ack"] is None
    spool.acknowledge_delivery(first, receipt(first))
    assert spool.status()["last_ack"] is not None
    store.stage_live(start + 304)
    second = spool.next_delivery("live_windows", time.time())
    data = json.loads(second.payload)
    assert data["windows"][0]["sample_count"] == 3
    assert data["windows"][0]["value_sum"] == "12"


def test_open_windows_wait_and_acknowledged_local_event_keys_are_bounded(spool):
    start = int(time.time() // 300) * 300
    store = configured(spool)
    store.append([item("a", "2", start + 1)])
    store.stage_live(start + 200)
    assert spool.next_delivery("live_windows", time.time()) is None
    store.stage_live(start + 302)
    delivery = spool.next_delivery("live_windows", time.time())
    spool.acknowledge_delivery(delivery, receipt(delivery))
    store.stage_live(start + 90000)
    with spool.connect() as db:
        assert db.execute("SELECT count(*) FROM summary_events").fetchone()[0] == 0
        assert db.execute("SELECT count(*) FROM summary_live").fetchone()[0] == 0
    store.append([item("a", "2", start + 1)])
    store.stage_live(start + 90001)
    assert spool.next_delivery("live_windows", time.time()) is None


async def test_real_recorder_summaries_resume_between_pages_without_repeating_rows(
    hass, recorder_mock, runtime
):
    start = int((time.time() - 7200) // 300) * 300

    def insert():
        with session_scope(hass=hass) as session:
            meta = StatesMeta(entity_id="sensor.temperature")
            attrs = StateAttributes(shared_attrs='{"unit_of_measurement":"°C"}')
            session.add_all([meta, attrs])
            session.flush()
            for index in range(205):
                session.add(
                    States(
                        metadata_id=meta.metadata_id,
                        attributes_id=attrs.attributes_id,
                        state="5",
                        last_updated_ts=start + index,
                    )
                )
            session.add(
                States(
                    metadata_id=meta.metadata_id,
                    attributes_id=attrs.attributes_id,
                    state="9",
                    last_updated_ts=start + 300,
                )
            )

    await recorder_mock.async_add_executor_job(insert)
    runtime.windows = configured(runtime.spool)
    recovery = WindowRecovery(runtime)
    assert await recovery.once("sensor.temperature")
    assert runtime.spool.next_delivery("history_windows", time.time()) is None
    previous = runtime.windows.checkpoint("sensor.temperature")
    runtime.windows = configured(runtime.spool)
    assert runtime.windows.checkpoint("sensor.temperature") == previous
    assert await recovery.once("sensor.temperature")
    assert await recovery.once("sensor.temperature")
    delivery = runtime.spool.next_delivery("history_windows", time.time())
    windows = json.loads(delivery.payload)["windows"]
    assert len(windows) == 2
    assert windows[0]["sample_count"] == 205
    assert Decimal(windows[0]["value_sum"]) == 1025
    assert windows[1]["sample_count"] == 1
    assert datetime.fromisoformat(windows[1]["starts_at"]).timestamp() == start + 300


async def test_empty_recorder_ranges_advance_without_inventing_zero(hass, recorder_mock, runtime):
    runtime.windows = configured(runtime.spool)
    recovery = WindowRecovery(runtime)
    assert await recovery.once("sensor.temperature")
    assert runtime.spool.next_delivery("history_windows", time.time()) is None
    assert runtime.windows.checkpoint("sensor.temperature")["completed"]
