import asyncio
import json
import time
from datetime import datetime
from decimal import Decimal
from hashlib import sha256
from unittest.mock import AsyncMock, patch

import pytest
from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
from homeassistant.helpers.recorder import session_scope

from custom_components.registros_camaras_v2 import recovery
from custom_components.registros_camaras_v2 import spool as spool_module
from custom_components.registros_camaras_v2.native_statistics import POLICY as STATISTICS
from custom_components.registros_camaras_v2.protocol import InvalidReceipt, encode
from custom_components.registros_camaras_v2.recovery import WindowRecovery, timestamp
from custom_components.registros_camaras_v2.spool import Spool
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


async def test_server_gap_review_queues_only_bad_ranges_and_rechecks_after_an_hour(
    recorder_mock, runtime
):
    end = 1_800_000_000
    runtime.windows.finish_review(end - 900)
    entity = "sensor.temperature"
    gap = {
        "entity_key": entity,
        "from": timestamp(end - 600),
        "to": timestamp(end),
        "needs_recovery": True,
    }
    runtime.client.request = AsyncMock(
        return_value={
            "source_id": BINDING.source_id,
            "data": [gap, {**gap, "entity_key": "sensor.other"}, {**gap, "needs_recovery": False}],
        }
    )
    with patch.object(recovery, "time") as clock:
        clock.time.return_value = end + 120
        await runtime.recovery.review()
        await runtime.recovery.review()
        runtime.client.request.assert_awaited_once()
        assert await runtime.recovery.once(entity)
        saved = runtime.windows.checkpoint(entity)
        assert (saved["from"], saved["to"], saved["empty_windows"]) == (end - 600, end, 2)
        assert not await runtime.recovery.once(entity)
        runtime.client.request.return_value["data"] = []
        clock.time.return_value += 900
        await runtime.recovery.review()
        assert not await runtime.recovery.once(entity)
        runtime.client.request.return_value["data"] = [gap]
        clock.time.return_value += 2700
        await runtime.recovery.review()
        assert await runtime.recovery.once(entity)
        assert runtime.spool.next_delivery("history_windows", end + 4000) is None


async def test_native_statistics_resume_pending_bytes_then_wait_for_a_request(runtime):
    entity = "sensor.temperature"
    stats = runtime.statistics
    await runtime.disk(stats.open)
    payload, digest = await runtime.disk(
        stats.stage, entity, 300, [{"starts_at": timestamp(0), "mean": 5}]
    )
    runtime.client.catalogue = AsyncMock(
        return_value={**CATALOGUE, "storage_policy": {"statistics_protocol": STATISTICS}}
    )
    runtime.client.request = AsyncMock(
        return_value={
            "source_id": BINDING.source_id,
            "epoch_key": BINDING.epoch_key,
            "protocol_version": STATISTICS,
            "entity_key": entity,
            "payload_sha256": digest,
            "processed": True,
        }
    )
    runtime.recovery.query = AsyncMock()
    waiting = asyncio.Event()

    async def idle():
        waiting.set()
        await asyncio.Future()

    with patch.object(stats.requested, "wait", side_effect=idle):
        task = asyncio.create_task(stats.run())
        try:
            await asyncio.wait_for(waiting.wait(), 2)
            runtime.client.request.assert_awaited_once_with(
                "POST", "/api/ingestion/statistics", payload
            )
            runtime.recovery.query.assert_not_awaited()
            assert (await runtime.disk(stats.load, entity))[1] is None
        finally:
            task.cancel()
            with pytest.raises(asyncio.CancelledError):
                await task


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
    runtime.windows.request_period("sensor.temperature", start, start + 600)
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
    assert not await recovery.once("sensor.temperature")
    runtime.windows.request_period("sensor.temperature", 0, 21600)
    assert await recovery.once("sensor.temperature")
    assert runtime.spool.next_delivery("history_windows", time.time()) is None
    assert runtime.windows.checkpoint("sensor.temperature")["completed"]
    assert runtime.windows.checkpoint("sensor.temperature")["empty_windows"] == 72
    assert not await recovery.once("sensor.temperature")
    assert not runtime.spool.status()["recorder_failures"]


def test_upgrade_retries_previously_blocked_history_only_once(spool):
    store = configured(spool)
    entity = "sensor.temperature"
    checkpoint = {"from": 0, "to": 300, "completed": True}
    store.save_history(entity, None, checkpoint, [json.loads(item("a", "3", 0)[1])], 302)
    pending = spool.next_delivery("history_windows", 303)
    with spool.connect() as db:
        db.execute(
            "UPDATE outbox SET state='blocked', error='http_422' WHERE key=?", (pending.key,)
        )
        db.execute("ALTER TABLE outbox DROP COLUMN rejections")
    spool.open()
    assert spool.next_delivery("history_windows", 304) == pending
    spool.fail_delivery(pending, "http_422", None)
    spool.open()
    assert spool.next_delivery("history_windows", 305) is None
    assert spool.status()["rejected_batches"][0]["rejections"] == 1


async def test_failed_page_resumes_after_restart_without_double_counting(recorder_mock, runtime):
    entity = "sensor.temperature"
    start = 1_800_000_000
    rows = [
        {
            "state_id": i,
            "last_updated_ts": start + i,
            "state": "2",
            "shared_attrs": '{"unit_of_measurement":"°C"}',
        }
        for i in range(101)
    ]
    with patch.object(recovery, "time") as clock:
        clock.time.return_value = start + 720
        worker = WindowRecovery(runtime)
        runtime.windows.request_period(entity, start, start + 600)
        worker.query = AsyncMock(side_effect=[rows, RuntimeError("recorder_query_failed")])
        assert await worker.once(entity)
        with pytest.raises(RuntimeError):
            await worker.once(entity)
        assert runtime.spool.next_delivery("history_windows", start + 720) is None
        runtime.spool = Spool(runtime.spool.path, BINDING)
        runtime.spool.open()
        runtime.windows = configured(runtime.spool)
        worker = WindowRecovery(runtime)
        worker.query = AsyncMock(return_value=rows[100:])
        clock.time.return_value += 59
        assert not await worker.once(entity)
        worker.query.assert_not_awaited()
        clock.time.return_value += 1
        assert await worker.once(entity)
        assert worker.query.await_args.args[-1] == {"timestamp": start + 99, "state_id": 99}
        delivery = runtime.spool.next_delivery("history_windows", start + 780)
        (window,) = json.loads(delivery.payload)["windows"]
        assert (window["sample_count"], window["value_sum"]) == (101, "202")
        assert not runtime.spool.status()["recorder_failures"]


async def test_processing_failure_retries_only_original_range(recorder_mock, runtime):
    start = 1_800_000_000
    entity = "sensor.temperature"
    bad = {"state_id": 1, "last_updated_ts": start, "state": "unknown", "shared_attrs": "[1]"}
    worker = WindowRecovery(runtime)
    runtime.windows.request_period(entity, start, start + 300)
    worker.query = AsyncMock(side_effect=[[bad], [bad], [{**bad, "shared_attrs": "{}"}]])
    with patch.object(recovery, "time") as clock:
        clock.time.return_value = start + 660
        for delay in (60, 120):
            with pytest.raises(ValueError, match="recorder_attributes_not_an_object"):
                await worker.once(entity)
            failure = runtime.spool.status()["recorder_failures"][entity]
            assert failure["next_attempt"] == clock.time.return_value + delay
            assert (failure["start"], failure["end"]) == (start, start + 300)
            if delay == 60:
                clock.time.return_value += delay
        await runtime.retry()
        assert await worker.once(entity)
        assert worker.query.await_args.args[-3:] == (start, start + 300, None)
        saved = runtime.windows.checkpoint(entity)
        assert saved["invalid_windows"] == 1 and saved["empty_windows"] == 0
        assert not runtime.spool.status()["recorder_failures"]


@pytest.mark.parametrize("lane", ["live", "history"])
def test_rejected_batch_backoff_isolation_and_manual_recovery(spool, lane):
    store = configured(spool)
    kind = lane + "_windows"

    def stage(start):
        row = item(str(start), "3", start)
        if lane == "live":
            store.append([row])
            store.stage_live(start + 302)
        else:
            entity = "sensor.temperature"
            checkpoint = {"from": start, "to": start + 300, "completed": True}
            store.save_history(
                entity, store.checkpoint(entity), checkpoint, [json.loads(row[1])], start + 302
            )

    stage(0)
    now = 1000
    first = spool.next_delivery(kind, now)
    with patch.object(spool_module, "time") as clock:
        for delay in (300, 1800, 21600):
            clock.time.return_value = now
            spool.fail_delivery(first, "http_422", None)
            assert spool.next_delivery(kind, now + delay - 1) is None
            assert spool.status()["rejected_batches"][0]["next_attempt"] == now + delay
            now += delay
            assert spool.next_delivery(kind, now) == first
        spool.fail_delivery(first, "http_422", None)
    assert spool.status()["blocked_deliveries"] == 1
    assert spool.next_delivery(kind, now + 86400) is None
    stage(300)
    second = spool.next_delivery(kind, now)
    assert second and second.key != first.key
    spool.acknowledge_delivery(second, receipt(second))
    spool.retry_blocked()
    assert spool.next_delivery(kind, now) == first
    spool.acknowledge_delivery(first, receipt(first))
    assert spool.next_delivery(kind, now) is None
    assert not spool.status()["delivery_errors"]
