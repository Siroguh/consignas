"""Capture, disk writer and independent live/history senders."""

import asyncio
import json
import logging
import random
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
from homeassistant.helpers.json import JSONEncoder

from .const import (
    CONF_CUSTODY_URL,
    CONF_ENTITIES,
    CONF_EPOCH_KEY,
    CONF_SOURCE_ID,
    DOMAIN,
    FLUSH_INTERVAL,
    LANES,
    MAX_MEMORY_BYTES,
    MAX_MEMORY_ITEMS,
    SEND_INTERVAL,
)
from .protocol import Binding
from .recovery import Recovery
from .spool import CapacityError, Spool
from .transport import Client, TransportError
from .windows import POLICY, WindowRecovery, WindowStore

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
        self.transport_error = None
        self.retry_after = 0.0
        self.failures = 0
        self.lost_reports = 0
        self.total_lost = 0
        self.gap_started = None
        self.last_capture = None
        self.last_event_seen = dict.fromkeys(entry.data[CONF_ENTITIES])
        self.status = {}
        self.recovery = Recovery(self)
        self.recovery_errors = {}
        self.last_heartbeat = 0
        self.window_policy = None
        self.windows = None

    async def disk(self, function, *args):
        future = self.hass.async_add_executor_job(function, *args)
        try:
            return await asyncio.shield(future)
        except asyncio.CancelledError:
            # Executor writes keep running after cancellation; wait before unloading custody...
            await future
            raise

    async def start(self):
        await self.disk(self.spool.open)
        store = WindowStore(self.spool)
        self.window_policy = await self.disk(store.restore)
        if self.window_policy:
            self.windows = store
            self.recovery = WindowRecovery(self)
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
        self.tasks.extend(
            self.entry.async_create_background_task(
                self.hass, self.send_loop(lane), f"{DOMAIN} {lane}"
            )
            for lane in LANES
        )
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.recovery_loop(), f"{DOMAIN} Recorder"
            )
        )
        self.tasks.extend(
            self.entry.async_create_background_task(
                self.hass, self.publish_loop(kind), f"{DOMAIN} {kind}"
            )
            for kind in ("history_page", "capture_event", "live_windows", "history_windows")
        )
        self.tasks.append(
            self.entry.async_create_background_task(
                self.hass, self.window_loop(), f"{DOMAIN} five-minute summaries"
            )
        )

    async def window_loop(self):
        while not self.stopping:
            try:
                catalogue = await self.client.catalogue()
                policy = catalogue.get("storage_policy")
                if policy and policy.get("protocol_version") == POLICY:
                    if (
                        catalogue["source_id"] != self.binding.source_id
                        or self.binding.epoch_key not in catalogue["epochs"]
                    ):
                        raise ValueError("summary_destination_changed")
                    if self.window_policy is None:
                        store = WindowStore(self.spool)
                        await self.disk(store.configure, policy, catalogue["sensors"])
                        self.windows = store
                        self.window_policy = policy
                        self.recovery = WindowRecovery(self)
                    while await self.disk(self.windows.migrate_pending):
                        pass
                    await self.disk(self.windows.stage_live, time.time())
                self.transport_error = None
            except TransportError as err:
                self.transport_error = err.code
            except (OSError, sqlite3.Error, ValueError) as err:
                self.storage_error = str(err)
            await asyncio.sleep(30)

    async def recovery_loop(self):
        while not self.stopping:
            progress = False
            for entity in self.entry.data[CONF_ENTITIES]:
                try:
                    progress |= await self.recovery.once(entity)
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
        if self.window_policy and kind == "history_page":
            return False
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
                    "namespace": "ha-report-v1",
                    "event_key": key,
                    "state": state.state,
                    "unit": state.attributes.get("unit_of_measurement"),
                    "timestamp": timestamp.isoformat(),
                    "attributes": dict(state.attributes),
                    "ha_event_type": event.event_type,
                },
                cls=JSONEncoder,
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
            await self.disk(self.windows.append if self.window_policy else self.spool.append, rows)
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

    async def deliver_once(self, lane: str) -> bool:
        if self.window_policy:
            return False
        if time.time() < self.retry_after:
            return False
        batch = await self.disk(self.spool.next_batch, lane, time.time())
        if batch is None:
            return False
        try:
            receipt = await self.client.send(self.binding, batch)
        except TransportError as err:
            self.transport_error = err.code
            if err.blocked:
                await self.disk(self.spool.fail, batch, err.code, None)
            else:
                self.failures += 1
                delay = 300 if err.auth else min(300, 2 ** min(self.failures, 8))
                self.retry_after = time.time() + delay + random.uniform(0, 1)
                await self.disk(self.spool.fail, batch, err.code, self.retry_after)
            return False
        await self.disk(self.spool.acknowledge, batch, receipt)
        self.transport_error = None
        self.failures = 0
        return True

    async def send_loop(self, lane: str):
        while not self.stopping:
            try:
                delivered = await self.deliver_once(lane)
            except (OSError, sqlite3.Error, ValueError) as err:
                self.storage_error = type(err).__name__
                delivered = False
            if not delivered:
                await asyncio.sleep(SEND_INTERVAL)

    async def refresh_status(self):
        self.status = await self.disk(self.spool.status)
        self.status.update(
            {
                "memory_reports": len(self.pending),
                "memory_bytes": self.memory_bytes,
                "storage_error": self.storage_error,
                "transport_error": self.transport_error,
                "last_capture": self.last_capture,
                "last_event_seen": dict(self.last_event_seen),
                "dropped_this_session": self.total_lost,
                "retry_after": self.retry_after,
                "recovery_errors": dict(self.recovery_errors),
                "storage_policy": self.window_policy,
            }
        )
        return self.status

    async def retry(self):
        await self.disk(self.spool.retry_blocked)
        self.retry_after = 0
        self.failures = 0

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
