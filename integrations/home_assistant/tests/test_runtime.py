import json
import time
from unittest.mock import AsyncMock, patch

import pytest

from custom_components.registros_camaras_v2.spool import CapacityError
from custom_components.registros_camaras_v2.transport import TransportError

from .conftest import receipt


async def test_real_ha_events_capture_equal_reports_without_duplication(hass, runtime):
    for _ in range(3):
        hass.states.async_set("sensor.temperature", "5", {"unit_of_measurement": "°C"})
        await hass.async_block_till_done()
    hass.states.async_set("sensor.unselected", "6")
    await hass.async_block_till_done()
    await runtime.flush()
    batch = await runtime.disk(runtime.spool.next_batch, "live", time.time())
    items = json.loads(batch.payload)["items"]
    assert len(items) == 3
    assert len({i["event_key"] for i in items}) == 3
    assert [i["state"] for i in items] == ["5", "5", "5"]
    assert [i["ha_event_type"] for i in items] == [
        "state_changed",
        "state_reported",
        "state_reported",
    ]


async def test_unavailable_empty_and_unknown_states_are_preserved(hass, runtime):
    for value in ["unavailable", "unknown", ""]:
        hass.states.async_set("sensor.temperature", value)
        await hass.async_block_till_done()
    await runtime.flush()
    batch = await runtime.disk(runtime.spool.next_batch, "live", time.time())
    assert [i["state"] for i in json.loads(batch.payload)["items"]] == [
        "unavailable",
        "unknown",
        "",
    ]


async def test_lost_ack_retries_identical_bytes(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    await runtime.flush()
    runtime.client.send.side_effect = TransportError("connection_failed")
    assert not await runtime.deliver_once("live")
    first = runtime.client.send.call_args.args[1]
    with runtime.spool.connect() as db:
        db.execute("UPDATE batches SET next_attempt=0")
    runtime.retry_after = 0
    runtime.client.send.side_effect = None
    runtime.client.send.return_value = receipt(first)
    assert await runtime.deliver_once("live")
    second = runtime.client.send.call_args.args[1]
    assert second.payload == first.payload
    assert second.key == first.key
    assert (await runtime.refresh_status())["pending_reports"] == 0


async def test_disk_failure_keeps_memory_until_retry(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    with patch.object(runtime.spool, "append", side_effect=CapacityError):
        with pytest.raises(CapacityError):
            await runtime.flush()
    assert len(runtime.pending) == 1
    await runtime.flush()
    assert len(runtime.pending) == 0
    assert (await runtime.refresh_status())["pending_reports"] == 1


async def test_overflow_is_recorded_as_a_gap(hass, runtime, monkeypatch):
    monkeypatch.setattr("custom_components.registros_camaras_v2.runtime.MAX_MEMORY_ITEMS", 1)
    for value in ["5", "6", "7"]:
        hass.states.async_set("sensor.temperature", value)
        await hass.async_block_till_done()
    await runtime.flush()
    status = await runtime.refresh_status()
    assert status["pending_reports"] == 1
    assert status["gap_events"] == 1
    assert status["dropped_this_session"] == 2


async def test_setup_and_unload_flush_pending_capture(hass, entry, tmp_path):
    hass.config.config_dir = str(tmp_path)
    with (
        patch(
            "custom_components.registros_camaras_v2.transport.Client.catalogue",
            new=AsyncMock(side_effect=TransportError("connection_failed")),
        ),
        patch(
            "custom_components.registros_camaras_v2.transport.Client.send",
            new=AsyncMock(side_effect=TransportError("connection_failed")),
        ),
        patch(
            "custom_components.registros_camaras_v2.transport.Client.publish",
            new=AsyncMock(side_effect=TransportError("connection_failed")),
        ),
    ):
        assert await hass.config_entries.async_setup(entry.entry_id)
        await hass.async_block_till_done()
        hass.states.async_set("sensor.temperature", "5")
        await hass.async_block_till_done()
        runtime = entry.runtime_data
        assert await hass.config_entries.async_unload(entry.entry_id)
        assert not runtime.pending
        assert not runtime.unsubscribers
        assert (await runtime.disk(runtime.spool.status))["pending_reports"] == 1


async def test_failed_unload_keeps_capture_and_memory_alive(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    with patch.object(runtime.spool, "append", side_effect=CapacityError):
        with pytest.raises(CapacityError):
            await runtime.stop()
    assert not runtime.stopping
    assert len(runtime.unsubscribers) == 2
    assert len(runtime.pending) == 1
    hass.states.async_set("sensor.temperature", "6")
    await hass.async_block_till_done()
    await runtime.flush()
    assert (await runtime.refresh_status())["pending_reports"] == 2
