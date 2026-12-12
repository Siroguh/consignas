import json
import time
from datetime import datetime
from decimal import Decimal
from hashlib import sha256
from unittest.mock import patch

import pytest
from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
from homeassistant.helpers.recorder import session_scope

from custom_components.registros_camaras_v2.protocol import InvalidReceipt, encode
from custom_components.registros_camaras_v2.recovery import timestamp
from custom_components.registros_camaras_v2.windows import (
    POLICY,
    WindowRecovery,
    WindowStore,
    add,
)

from .conftest import BINDING, CATALOGUE
from .conftest import receipt as batch_receipt
from .test_recovery import delivery_receipt, seed


@pytest.fixture
def mock_recorder_before_hass(recorder_db_url):
    yield


def configured(spool, start):
    store = WindowStore(spool)
    store.configure(
        {"live_from": timestamp(start), "protocol_version": POLICY, "mode": "five_minute"},
        CATALOGUE["sensors"],
    )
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


def test_live_retry_and_restart_keep_exact_summary_and_bad_ack_keeps_custody(spool):
    start = int(time.time() // 300) * 300 - 600
    store = configured(spool, start)
    rows = [item("a", "1", start + 1), item("b", "8", start + 2)]
    store.append(rows)
    store.append(rows)
    store.stage_live(start + 302)
    first = spool.next_delivery("live_windows", time.time())
    data = json.loads(first.payload)
    assert data["windows"][0]["sample_count"] == 2
    assert data["windows"][0]["value_sum"] == "9"
    store = WindowStore(spool)
    assert store.restore()["protocol_version"] == POLICY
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
    store = configured(spool, start)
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
    runtime.windows = configured(runtime.spool, start)
    recovery = WindowRecovery(runtime)
    assert await recovery.once("sensor.temperature")
    assert runtime.spool.next_delivery("history_windows", time.time()) is None
    previous = runtime.windows.checkpoint("sensor.temperature")
    runtime.windows = WindowStore(runtime.spool)
    runtime.windows.restore()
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
    runtime.windows = configured(runtime.spool, 0)
    recovery = WindowRecovery(runtime)
    assert await recovery.once("sensor.temperature")
    assert runtime.spool.next_delivery("history_windows", time.time()) is None
    assert runtime.windows.checkpoint("sensor.temperature")["completed"]


async def test_runtime_switches_to_summary_capture_and_persists_policy(runtime):
    start = int(time.time() // 300) * 300
    catalogue = {
        **CATALOGUE,
        "storage_policy": {
            "live_from": timestamp(start),
            "protocol_version": POLICY,
            "mode": "five_minute",
        },
    }
    with (
        patch.object(runtime.client, "catalogue", return_value=catalogue),
        patch(
            "custom_components.registros_camaras_v2.runtime.asyncio.sleep",
            side_effect=RuntimeError("iteration complete"),
        ),
    ):
        with pytest.raises(RuntimeError, match="iteration complete"):
            await runtime.window_loop()
    runtime.pending.append(item("live", "7", start + 1))
    runtime.memory_bytes = len(runtime.pending[0][1])
    await runtime.flush()
    assert runtime.spool.next_batch("live", time.time()) is None
    assert not await runtime.deliver_once("live")
    with runtime.spool.connect() as db:
        assert db.execute("SELECT count(*) FROM summary_live").fetchone()[0] == 1


async def test_transition_drains_frozen_history_and_live_only_after_exact_receipts(
    hass, recorder_mock, runtime
):
    await seed(recorder_mock, hass, count=2)
    await runtime.recovery.once("sensor.temperature")
    old_history = runtime.spool.next_delivery("history_page", time.time())
    runtime.spool.fail_delivery(old_history, "http_503", 0)
    start = int(time.time() // 300) * 300 - 600
    runtime.spool.append([item("old-live", "2", start - 1)])
    old_live = runtime.spool.next_batch("live", time.time())
    runtime.windows = configured(runtime.spool, start)
    runtime.window_policy = runtime.windows.restore()
    runtime.windows.append([item("new-live", "7", start + 1)])
    runtime.windows.stage_live(start + 302)
    current = runtime.spool.next_delivery("live_windows", time.time())
    runtime.spool.acknowledge_delivery(current, receipt(current))
    assert runtime.spool.status()["recovery_delivery_errors"] == ["http_503"]
    bad = delivery_receipt(old_history)
    bad["payload_sha256"] = "0" * 64
    with patch.object(runtime.client, "publish", return_value=bad):
        with pytest.raises(InvalidReceipt):
            await runtime.publish_once("history_page")
    assert runtime.spool.next_delivery("history_page", time.time()).payload == old_history.payload
    with patch.object(runtime.client, "publish", return_value=delivery_receipt(old_history)):
        assert await runtime.publish_once("history_page")
    with patch.object(runtime.client, "send", return_value=batch_receipt(old_live)):
        assert await runtime.deliver_once("live")
    status = runtime.spool.status()
    assert status["pending_reports"] == 0
    assert not status["recovery_delivery_errors"]
    assert not status["delivery_queues"]


@pytest.mark.parametrize("kind", ["batch", "page"])
async def test_compacted_receipt_requires_original_hash_and_explicit_review_disposition(
    hass, recorder_mock, runtime, kind
):
    if kind == "page":
        await seed(recorder_mock, hass, count=1)
        await runtime.recovery.once("sensor.temperature")
        pending = runtime.spool.next_delivery("history_page", time.time())
        ack = delivery_receipt(pending)
        del ack["batch"]
        acknowledge = runtime.spool.acknowledge_delivery
    else:
        runtime.spool.append([item("old", "2", time.time() - 600)])
        pending = runtime.spool.next_batch("live", time.time())
        ack = batch_receipt(pending)
        del ack["items"]
        acknowledge = runtime.spool.acknowledge
    ack.update(compacted=True, retention=POLICY)
    with pytest.raises(InvalidReceipt):
        acknowledge(pending, ack)
    ack["review_required"] = False
    wrong = {**ack, "payload_sha256": "0" * 64}
    with pytest.raises(InvalidReceipt):
        acknowledge(pending, wrong)
    acknowledge(pending, ack)
    assert runtime.spool.status()["last_ack"] is not None
