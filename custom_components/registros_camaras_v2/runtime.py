"""Capture, disk writer and independent live/history senders."""

import asyncio
import json
import logging
import sqlite3
import time
from collections import deque
from contextlib import suppress
from pathlib import Path
from uuid import uuid4

from homeassistant.const import CONF_API_KEY, CONF_URL
from homeassistant.core import Event, HomeAssistant, callback
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.event import (
    async_track_state_change_event,
    async_track_state_report_event,
)

from .const import (
    CONF_CUSTODY_URL,
    CONF_ENTITIES,
    CONF_EPOCH_KEY,
    CONF_SOURCE_ID,
    DOMAIN,
    FLUSH_INTERVAL,
    MAX_MEMORY_BYTES,
    MAX_MEMORY_ITEMS,
    SEND_INTERVAL,
)
from .native_statistics import NativeStatistics
from .protocol import Binding
from .recovery import WindowRecovery
from .spool import CapacityError, Spool
from .transport import Client, TransportError
from .windows import WindowStore

_LOGGER = logging.getLogger(__name__)


class Runtime:
    def __init__(self, hass: HomeAssistant, entry):
        self.hass = hass
        self.entry = entry
        self.binding = Binding(
            entry.data.get(CONF_CUSTODY_URL, entry.data[CONF_URL]),
            entry.data[CONF_SOURCE_ID],
            entry.data[CONF_EPOCH_KEY],
        )
        self.spool = Spool(
            Path(hass.config.path(".storage", f"{DOMAIN}.{entry.entry_id}.sqlite3")), self.binding
        )
        self.client = Client(
            async_get_clientsession(hass), entry.data[CONF_URL], entry.data[CONF_API_KEY]
        )
        self.pending = deque()
        self.memory_bytes = 0
        self.ready = asyncio.Event()
        self.tasks = []
        self.unsubscribers = []
        self.stopping = False
        self.stop_lock = asyncio.Lock()
        self.storage_error = None
        self.lost_reports = 0
        self.total_lost = 0
        self.gap_started = None
        self.last_capture = None
        self.last_event_seen = dict.fromkeys(entry.data[CONF_ENTITIES])
        self.status = {}
        self.recovery_errors = {}
        self.last_heartbeat = 0
        self.recovery = WindowRecovery(self)
        self.statistics = NativeStatistics(self)

    async def disk(self, function, *args):
        future = self.hass.async_add_executor_job(function, *args)
        try:
            return await asyncio.shield(future)
        except asyncio.CancelledError:
            # Executor writes keep running after cancellation; wait before unloading custody...
            await future
            raise

    async def start(self):
        self.windows = WindowStore(self.spool)
        sensors = self.entry.data.get("sensors")
        if not sensors:
            catalogue = await self.client.catalogue()
            if (
                catalogue["source_id"] != self.binding.source_id
                or self.binding.epoch_key not in catalogue["epochs"]
            ):
                raise ValueError("summary_destination_changed")
            sensors = catalogue["sensors"]
            self.hass.config_entries.async_update_entry(
                self.entry, data={**self.entry.data, "sensors": sensors}
            )
        await self.disk(self.spool.open)
        await self.disk(self.windows.configure, sensors)
        if not set(self.entry.data[CONF_ENTITIES]).issubset(self.windows.units):
            raise ValueError("unknown_sensor")
        self._subscribe()
        self._start_tasks()

    @callback
    def _subscribe(self):
        entities = self.entry.data[CONF_ENTITIES]
        self.unsubscribers = [
            async_track_state_change_event(self.hass, entities, self.capture),
            async_track_state_report_event(self.hass, entities, self.capture),
        ]

    def _start_tasks(self):
        self.tasks = [
            self.entry.async_create_background_task(
                self.hass, self.write_loop(), f"{DOMAIN} writer"
            )
        ]
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.recovery_loop(), f"{DOMAIN} Recorder"
            )
        )
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.quality_loop(), f"{DOMAIN} coverage"
            )
        )
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.statistics.run(), f"{DOMAIN} Recorder statistics"
            )
        )
        self.tasks.extend(
            self.entry.async_create_background_task(
                self.hass, self.publish_loop(kind), f"{DOMAIN} {kind}"
            )
            for kind in ("capture_event", "live_windows", "history_windows")
        )
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.window_loop(), f"{DOMAIN} five-minute summaries"
            )
        )

    async def window_loop(self):
        while not self.stopping:
            try:
                await self.disk(self.windows.stage_live, time.time())
            except CapacityError:
                # Undelivered generations stay in summary_live until space is available.
                pass
            except (OSError, sqlite3.Error, ValueError) as err:
                self.storage_error = str(err)
            await asyncio.sleep(30)

    async def quality_loop(self):
        while not self.stopping:
            try:
                await self.recovery.review()
                self.recovery_errors.pop("quality", None)
            except (
                TransportError,
                KeyError,
                RuntimeError,
                OSError,
                sqlite3.Error,
                ValueError,
                TypeError,
            ) as err:
                self.recovery_errors["quality"] = type(err).__name__
            await asyncio.sleep(900)

    async def recovery_loop(self):
        while not self.stopping:
            progress = False
            for entity in self.entry.data[CONF_ENTITIES]:
                try:
                    result = await self.recovery.once(entity)
                    if result is None:
                        continue
                    progress |= result
                    self.recovery_errors.pop(entity, None)
                except CapacityError:
                    # The checkpoint stays put until queued history has been delivered.
                    self.recovery_errors.pop(entity, None)
                except (
                    KeyError,
                    RuntimeError,
                    OSError,
                    sqlite3.Error,
                    ValueError,
                    TypeError,
                    OverflowError,
                ) as err:
                    code = type(err).__name__
                    if self.recovery_errors.get(entity) != code:
                        try:
                            await self.disk(
                                self.spool.event,
                                "history_limitation",
                                {
                                    "entity_key": entity,
                                    "reason": str(err) if isinstance(err, ValueError) else code,
                                },
                            )
                        except OSError, sqlite3.Error, CapacityError:
                            self.storage_error = "recovery_event_not_saved"
                    self.recovery_errors[entity] = code
            if time.time() - self.last_heartbeat >= 300:
                try:
                    await self.disk(
                        self.spool.event,
                        "heartbeat",
                        {
                            "last_event_seen": dict(self.last_event_seen),
                            "dropped_this_session": self.total_lost,
                        },
                    )
                    self.last_heartbeat = time.time()
                except OSError, sqlite3.Error, CapacityError:
                    self.storage_error = "heartbeat_not_saved"
            await asyncio.sleep(0.5 if progress else 60)

    async def publish_once(self, kind):
        delivery = await self.disk(self.spool.next_delivery, kind, time.time())
        if delivery is None:
            return False
        try:
            receipt = await self.client.publish(self.binding, delivery)
        except TransportError as err:
            retry_at = None if err.blocked else time.time() + (300 if err.auth else 30)
            await self.disk(self.spool.fail_delivery, delivery, err.code, retry_at)
            return False
        await self.disk(self.spool.acknowledge_delivery, delivery, receipt)
        return True

    async def publish_loop(self, kind):
        while not self.stopping:
            try:
                delivered = await self.publish_once(kind)
            except (OSError, sqlite3.Error, ValueError) as err:
                self.storage_error = type(err).__name__
                delivered = False
            if not delivered:
                await asyncio.sleep(SEND_INTERVAL)

    @callback
    def capture(self, event: Event):
        state = event.data.get("new_state")
        if self.stopping or state is None:
            return
        self.last_capture = time.time()
        self.last_event_seen[state.entity_id] = self.last_capture
        if len(self.pending) >= MAX_MEMORY_ITEMS or self.memory_bytes >= MAX_MEMORY_BYTES:
            self._gap()
            return
        key = str(uuid4())
        timestamp = event.data.get("last_reported", state.last_updated)
        try:
            payload = json.dumps(
                {
                    "entity_key": state.entity_id,
                    "state": state.state,
                    "unit": state.attributes.get("unit_of_measurement"),
                    "timestamp": timestamp.isoformat(),
                },
                ensure_ascii=False,
                allow_nan=False,
                separators=(",", ":"),
            ).encode()
        except TypeError, ValueError:
            self._gap()
            return
        if self.memory_bytes + len(payload) > MAX_MEMORY_BYTES:
            self._gap()
            return
        self.pending.append((key, payload))
        self.memory_bytes += len(payload)
        self.ready.set()

    @callback
    def _gap(self):
        self.lost_reports += 1
        self.total_lost += 1
        if self.gap_started is None:
            self.gap_started = time.time()
            _LOGGER.error(
                "Capture gap: memory capacity or serialization; inspect integration diagnostics"
            )
        self.ready.set()

    async def flush(self):
        if self.lost_reports:
            lost, started = self.lost_reports, self.gap_started
            await self.disk(
                self.spool.event, "capture_gap", {"reports": lost, "started_at": started}
            )
            self.lost_reports -= lost
            if not self.lost_reports:
                self.gap_started = None
        rows = list(self.pending)[:1000]
        if rows:
            await self.disk(self.windows.append, rows)
            for _, payload in rows:
                self.pending.popleft()
                self.memory_bytes -= len(payload)
        self.storage_error = None

    async def write_loop(self):
        while not self.stopping:
            try:
                await asyncio.wait_for(self.ready.wait(), timeout=1)
            except TimeoutError:
                continue
            self.ready.clear()
            await asyncio.sleep(FLUSH_INTERVAL)
            try:
                await self.flush()
            except (OSError, sqlite3.Error, CapacityError, ValueError) as err:
                self.storage_error = type(err).__name__
                await asyncio.sleep(1)
            if self.pending or self.lost_reports:
                self.ready.set()

    async def refresh_status(self):
        self.status = await self.disk(self.spool.status)
        self.status.update(
            {
                "memory_reports": len(self.pending),
                "memory_bytes": self.memory_bytes,
                "storage_error": self.storage_error,
                "last_capture": self.last_capture,
                "last_event_seen": dict(self.last_event_seen),
                "dropped_this_session": self.total_lost,
                "recovery_errors": dict(self.recovery_errors),
                "outside_recorder_retention": self.recovery.expired,
                "native_statistics": self.statistics.status(),
            }
        )
        return self.status

    async def retry(self):
        await self.disk(self.spool.retry_blocked)

    async def stop(self):
        async with self.stop_lock:
            await self._stop()

    async def _stop(self):
        if self.stopping:
            return
        self.stopping = True
        for unsubscribe in self.unsubscribers:
            unsubscribe()
        self.unsubscribers.clear()
        for task in self.tasks:
            task.cancel()
        for task in self.tasks:
            with suppress(asyncio.CancelledError):
                await task
        try:
            while self.pending or self.lost_reports:
                await self.flush()
            await self.disk(self.spool.close)
        except OSError, sqlite3.Error, CapacityError, ValueError:
            self.stopping = False
            self._subscribe()
            self._start_tasks()
            raise
