import json
import time
from unittest.mock import AsyncMock, patch

import pytest

from custom_components.registros_camaras_v2.spool import CapacityError
from custom_components.registros_camaras_v2.transport import TransportError

from .test_windows import receipt


async def test_real_ha_events_capture_equal_reports_without_duplication(hass, runtime):
    for _ in range(3):
        hass.states.async_set("sensor.temperature", "5", {"unit_of_measurement": "°C"})
        await hass.async_block_till_done()
    hass.states.async_set("sensor.unselected", "6")
    await hass.async_block_till_done()
    await runtime.flush()
    await runtime.disk(runtime.windows.stage_live, time.time() + 310)
    delivery = runtime.spool.next_delivery("live_windows", time.time())
    windows = json.loads(delivery.payload)["windows"]
    assert sum(w["sample_count"] for w in windows) == 3
    assert sum(int(w["value_sum"]) for w in windows) == 15
    assert all("state" not in w for w in windows)


async def test_unavailable_empty_and_unknown_states_are_preserved(hass, runtime):
    for value in ["unavailable", "unknown", ""]:
        hass.states.async_set("sensor.temperature", value)
        await hass.async_block_till_done()
    await runtime.flush()
    await runtime.disk(runtime.windows.stage_live, time.time() + 310)
    windows = json.loads(runtime.spool.next_delivery("live_windows", time.time()).payload)[
        "windows"
    ]
    assert sum(w["sample_count"] for w in windows) == 3
    assert all(w["numeric_count"] == 0 for w in windows)


async def test_lost_ack_retries_identical_bytes(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    await runtime.flush()
    await runtime.disk(runtime.windows.stage_live, time.time() + 310)
    runtime.client.publish.side_effect = TransportError("connection_failed")
    assert not await runtime.publish_once("live_windows")
    first = runtime.client.publish.call_args.args[1]
    with runtime.spool.connect() as db:
        db.execute("UPDATE outbox SET next_attempt=0")
    runtime.client.publish.side_effect = None
    runtime.client.publish.return_value = receipt(first)
    assert await runtime.publish_once("live_windows")
    second = runtime.client.publish.call_args.args[1]
    assert second.payload == first.payload
    assert second.key == first.key
    assert (await runtime.refresh_status())["open_windows"] == 0


async def test_disk_failure_keeps_memory_until_retry(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    with patch.object(runtime.windows, "append", side_effect=CapacityError):
        with pytest.raises(CapacityError):
            await runtime.flush()
    assert len(runtime.pending) == 1
    await runtime.flush()
    assert len(runtime.pending) == 0
    assert (await runtime.refresh_status())["open_windows"] == 1


async def test_overflow_is_recorded_as_a_gap(hass, runtime, monkeypatch):
    monkeypatch.setattr("custom_components.registros_camaras_v2.runtime.MAX_MEMORY_ITEMS", 1)
    for value in ["5", "6", "7"]:
        hass.states.async_set("sensor.temperature", value)
        await hass.async_block_till_done()
    await runtime.flush()
    status = await runtime.refresh_status()
    assert status["open_windows"] == 1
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
        assert (await runtime.disk(runtime.spool.status))["open_windows"] == 1


async def test_failed_unload_keeps_capture_and_memory_alive(hass, runtime):
    hass.states.async_set("sensor.temperature", "5")
    await hass.async_block_till_done()
    with patch.object(runtime.windows, "append", side_effect=CapacityError):
        with pytest.raises(CapacityError):
            await runtime.stop()
    assert not runtime.stopping
    assert len(runtime.unsubscribers) == 2
    assert len(runtime.pending) == 1
    hass.states.async_set("sensor.temperature", "6")
    await hass.async_block_till_done()
    await runtime.flush()
    assert (await runtime.refresh_status())["open_windows"] == 1
