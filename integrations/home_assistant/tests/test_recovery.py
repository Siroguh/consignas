import asyncio
import json
import time
from hashlib import sha256
from unittest.mock import AsyncMock, patch

import pytest
from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
from homeassistant.helpers.recorder import session_scope

from custom_components.registros_camaras_v2.protocol import Batch, encode
from custom_components.registros_camaras_v2.runtime import Runtime
from custom_components.registros_camaras_v2.spool import CapacityError, Spool
from custom_components.registros_camaras_v2.transport import TransportError

from .conftest import BINDING, receipt


@pytest.fixture
def mock_recorder_before_hass(recorder_db_url):
    yield


def delivery_receipt(delivery):
    page = json.loads(delivery.payload)
    result = {
        "protocol_version": "1",
        "source_id": BINDING.source_id,
        "epoch_key": BINDING.epoch_key,
        "kind": delivery.kind,
        "delivery_key": delivery.key,
        "payload_sha256": sha256(delivery.payload).hexdigest(),
        "custody": True,
    }
    if delivery.kind == "capture_event":
        result["capture_event_id"] = 1
    else:
        result.update(
            page_id=1,
            import_id=1,
            sequence=page["sequence"],
            cursor_after=page["cursor_after"],
            completed=page["completed"],
            batch=None,
        )
        if page["batch"]:
            batch = page["batch"]
            result["batch"] = receipt(
                Batch(batch["batch_key"], "history", encode(batch), len(batch["items"]))
            )
    return result


async def seed(recorder, hass, count=205):
    def insert():
        with session_scope(hass=hass) as session:
            meta = StatesMeta(entity_id="sensor.temperature")
            attrs = StateAttributes(shared_attrs='{"unit_of_measurement":"°C"}')
            session.add_all([meta, attrs])
            session.flush()
            # Equal timestamps and values still represent distinct Recorder rows...
            observed = time.time() - 3600
            for _ in range(count):
                session.add(
                    States(
                        metadata_id=meta.metadata_id,
                        attributes_id=attrs.attributes_id,
                        state="5",
                        last_updated_ts=observed,
                    )
                )

    await recorder.async_add_executor_job(insert)


async def test_real_recorder_pagination_survives_restart_without_losing_equal_rows(
    hass, recorder_mock, runtime
):
    await seed(recorder_mock, hass)
    assert await runtime.recovery.once("sensor.temperature")
    first = runtime.spool.next_delivery("history_page", time.time())
    first_page = json.loads(first.payload)
    assert len(first_page["batch"]["items"]) == 100
    assert not first_page["completed"]
    runtime.spool.close()
    runtime.spool = Spool(runtime.spool.path, BINDING)
    runtime.spool.open()
    assert runtime.spool.next_delivery("history_page", time.time()).payload == first.payload
    assert await runtime.recovery.once("sensor.temperature")
    assert await runtime.recovery.once("sensor.temperature")
    pages = []
    for _ in range(3):
        delivery = runtime.spool.next_delivery("history_page", time.time())
        pages.append(json.loads(delivery.payload))
        runtime.spool.acknowledge_delivery(delivery, delivery_receipt(delivery))
    keys = [item["event_key"] for page in pages for item in page["batch"]["items"]]
    assert len(set(keys)) == len(keys) == 205
    assert pages[1]["cursor_before"] == pages[0]["cursor_after"]
    assert pages[2]["completed"]
    assert runtime.spool.next_delivery("history_page", time.time()) is None
    assert not await runtime.recovery.once("sensor.temperature")


async def test_server_move_preserves_pending_bytes_and_recorder_checkpoint(
    hass, recorder_mock, runtime, entry
):
    await seed(recorder_mock, hass, count=2)
    await runtime.recovery.once("sensor.temperature")
    history = runtime.spool.next_delivery("history_page", time.time())
    checkpoint = runtime.spool.checkpoint("sensor.temperature")
    hass.states.async_set("sensor.temperature", "7")
    await hass.async_block_till_done()
    await runtime.flush()
    live = runtime.spool.next_batch("live", time.time())
    await runtime.stop()
    hass.config_entries.async_update_entry(
        entry,
        data={**entry.data, "url": "https://moved.example.test", "custody_url": BINDING.url},
    )
    moved = Runtime(hass, entry)
    moved.spool = Spool(runtime.spool.path, moved.binding)
    with patch.object(moved, "_start_tasks"):
        await moved.start()
    try:
        assert moved.client.url == "https://moved.example.test"
        assert moved.spool.checkpoint("sensor.temperature") == checkpoint
        assert moved.spool.next_delivery("history_page", time.time()).payload == history.payload
        assert moved.spool.next_batch("live", time.time()).payload == live.payload
        with patch.object(
            moved.client, "publish", new=AsyncMock(return_value=delivery_receipt(history))
        ):
            assert await moved.publish_once("history_page")
        with patch.object(moved.client, "send", new=AsyncMock(return_value=receipt(live))):
            assert await moved.deliver_once("live")
        assert moved.spool.status()["pending_reports"] == 0
        assert moved.spool.next_delivery("history_page", time.time()) is None
    finally:
        await moved.stop()


async def test_capacity_failure_does_not_advance_checkpoint_or_block_live_capture(
    hass, recorder_mock, runtime, monkeypatch
):
    await seed(recorder_mock, hass, 1)
    monkeypatch.setattr("custom_components.registros_camaras_v2.spool.MAX_HISTORY_BYTES", 1)
    with pytest.raises(CapacityError):
        await runtime.recovery.once("sensor.temperature")
    assert runtime.spool.checkpoint("sensor.temperature") is None
    assert runtime.spool.next_delivery("history_page", time.time()) is None
    hass.states.async_set("sensor.temperature", "7")
    await hass.async_block_till_done()
    await runtime.flush()
    assert runtime.spool.next_batch("live", time.time()) is not None


async def test_full_history_queue_waits_without_reporting_a_capture_failure(
    hass, recorder_mock, runtime
):
    await seed(recorder_mock, hass, count=2)
    runtime.last_heartbeat = time.time()
    with (
        patch("custom_components.registros_camaras_v2.spool.MAX_HISTORY_BYTES", 1),
        patch(
            "custom_components.registros_camaras_v2.runtime.asyncio.sleep",
            side_effect=asyncio.CancelledError,
        ),
        pytest.raises(asyncio.CancelledError),
    ):
        await runtime.recovery_loop()
    assert runtime.spool.checkpoint("sensor.temperature") is None
    assert not runtime.recovery_errors
    assert runtime.storage_error is None
    assert runtime.spool.status()["gap_events"] == 0
    assert await runtime.recovery.once("sensor.temperature")
    delivery = runtime.spool.next_delivery("history_page", time.time())
    assert len(json.loads(delivery.payload)["batch"]["items"]) == 2


async def test_empty_recorder_page_records_limitation_without_creating_a_reading(
    hass, recorder_mock, runtime
):
    assert await runtime.recovery.once("sensor.temperature")
    delivery = runtime.spool.next_delivery("history_page", time.time())
    page = json.loads(delivery.payload)
    assert page["batch"] is None
    assert page["completed"]
    assert "do not prove" in page["coverage_note"]
    runtime.spool.acknowledge_delivery(delivery, delivery_receipt(delivery))


async def test_remote_ack_loss_retries_the_frozen_page_and_bad_ack_keeps_custody(
    hass, recorder_mock, runtime
):
    await seed(recorder_mock, hass, 1)
    await runtime.recovery.once("sensor.temperature")
    with patch.object(
        runtime.client, "publish", new=AsyncMock(side_effect=TransportError("connection_failed"))
    ):
        assert not await runtime.publish_once("history_page")
    delivery = runtime.spool.next_delivery("history_page", time.time() + 60)
    bad = delivery_receipt(delivery)
    bad["cursor_after"] = None
    with pytest.raises(ValueError):
        runtime.spool.acknowledge_delivery(delivery, bad)
    with runtime.spool.connect() as db:
        db.execute("UPDATE outbox SET next_attempt=0")
    with patch.object(
        runtime.client, "publish", new=AsyncMock(return_value=delivery_receipt(delivery))
    ) as publish:
        assert await runtime.publish_once("history_page")
        assert publish.call_args.args[1].payload == delivery.payload


def test_events_are_published_with_their_original_bytes_and_restart_gap(spool):
    spool.event("capture_gap", {"reports": 3})
    spool.open()
    kinds = []
    while delivery := spool.next_delivery("capture_event", time.time()):
        event = json.loads(delivery.payload)
        kinds.append(event["kind"])
        spool.acknowledge_delivery(delivery, delivery_receipt(delivery))
    assert kinds == ["capture_resumed", "history_limitation", "source_restart", "capture_resumed"]
    assert spool.status()["gap_events"] == 2


async def test_blocked_history_cannot_skip_a_checkpoint_but_events_and_live_continue(
    hass, recorder_mock, runtime
):
    await seed(recorder_mock, hass)
    await runtime.recovery.once("sensor.temperature")
    await runtime.recovery.once("sensor.temperature")
    first = runtime.spool.next_delivery("history_page", time.time())
    runtime.spool.fail_delivery(first, "http_409", None)
    assert runtime.spool.next_delivery("history_page", time.time()) is None
    assert runtime.spool.next_delivery("capture_event", time.time()) is not None
    runtime.spool.retry_blocked()
    assert runtime.spool.next_delivery("history_page", time.time()).payload == first.payload
