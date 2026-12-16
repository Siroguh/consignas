"""Recover Recorder's native five-minute arithmetic statistics independently of samples."""

import asyncio
import math
import sqlite3
import time
from hashlib import sha256

from homeassistant.helpers.recorder import get_instance, session_scope

from .const import CONF_ENTITIES
from .protocol import encode
from .recovery import SETTLE_SECONDS, timestamp
from .transport import TransportError
from .windows import SECONDS

POLICY = "ha-five-minute-time-weighted-v1"
WEEK = 7 * 86400


def read_statistics(hass, entity, unit, cursor, cutoff):
    from homeassistant.components.recorder.db_schema import StatisticsMeta, StatisticsShortTerm
    from homeassistant.components.recorder.models.statistics import StatisticMeanType
    from sqlalchemy import select

    stats = StatisticsShortTerm
    with session_scope(hass=hass, read_only=True) as session:
        meta = session.scalar(select(StatisticsMeta).where(StatisticsMeta.statistic_id == entity))
        if meta is None:
            raise ValueError("statistics_unavailable")
        if (
            meta.source != "recorder"
            or meta.mean_type != StatisticMeanType.ARITHMETIC
            or meta.unit_of_measurement != unit
        ):
            raise ValueError("incompatible_statistic")
        if cursor is None:
            start = session.scalar(
                select(stats.start_ts)
                .where(stats.metadata_id == meta.id, stats.start_ts.is_not(None))
                .order_by(stats.start_ts)
                .limit(1)
            )
            if start is None or start >= cutoff:
                return cutoff, []
        else:
            # Recorder can finish a recent period after our first pass.
            start = cursor - 3600 if cutoff - cursor <= WEEK - 3600 else cursor
        end = min(int(start) + WEEK, cutoff)
        query = (
            select(stats.start_ts, stats.mean, stats.min, stats.max)
            .where(stats.metadata_id == meta.id, stats.start_ts >= start, stats.start_ts < end)
            .order_by(stats.start_ts)
        )
        windows = []
        for at, mean, low, high in session.execute(query):
            if mean is None or not math.isfinite(mean):
                continue
            if at % SECONDS or at + SECONDS > cutoff:
                raise ValueError("invalid_statistic_period")
            windows.append(
                {
                    "starts_at": timestamp(at),
                    "mean": mean,
                    "minimum": low if low is not None and math.isfinite(low) else None,
                    "maximum": high if high is not None and math.isfinite(high) else None,
                }
            )
        return end, windows


class NativeStatistics:
    def __init__(self, runtime):
        self.runtime = runtime
        self.entities = runtime.entry.data[CONF_ENTITIES]
        self.cursors = {}
        self.errors = {}
        self.enabled = False
        self.requested = asyncio.Event()

    def status(self):
        cutoff = self.cutoff()
        return {
            "sensors": len(self.entities),
            "caught_up": sum(t >= cutoff for t in self.cursors.values()),
            "oldest_cursor": min(self.cursors.values(), default=None),
            "errors": dict(self.errors),
        }

    @staticmethod
    def cutoff():
        return int(time.time() - SETTLE_SECONDS) // SECONDS * SECONDS

    def open(self):
        with self.runtime.spool.connect() as db:
            db.execute("""CREATE TABLE IF NOT EXISTS native_statistics (
                entity TEXT PRIMARY KEY, through INTEGER NOT NULL, payload BLOB, digest TEXT
            )""")

    def load(self, entity):
        with self.runtime.spool.connect() as db:
            return db.execute(
                "SELECT through,payload,digest FROM native_statistics WHERE entity=?", (entity,)
            ).fetchone()

    def stage(self, entity, end, windows):
        payload = digest = None
        if windows:
            payload = encode(
                {
                    "protocol_version": POLICY,
                    "epoch_key": self.runtime.binding.epoch_key,
                    "entity_key": entity,
                    "unit": self.runtime.windows.units[entity],
                    "generated_at": timestamp(time.time()),
                    "windows": windows,
                }
            )
            digest = sha256(payload).hexdigest()
        with self.runtime.spool.connect() as db:
            db.execute(
                "INSERT OR REPLACE INTO native_statistics VALUES (?,?,?,?)",
                (entity, end, payload, digest),
            )
        return payload, digest

    def acknowledge(self, entity, digest):
        with self.runtime.spool.connect() as db:
            if (
                db.execute(
                    "UPDATE native_statistics SET payload=NULL,digest=NULL "
                    "WHERE entity=? AND digest=?",
                    (entity, digest),
                ).rowcount
                != 1
            ):
                raise ValueError("statistics_checkpoint_changed")

    async def once(self, entity, cutoff):
        runtime = self.runtime
        saved = await runtime.disk(self.load, entity)
        end, payload, digest = saved or (None, None, None)
        if payload is None and (end is None or end < cutoff):
            recorder = get_instance(runtime.hass)
            if not recorder.recording or (
                recorder.entity_filter and not recorder.entity_filter(entity)
            ):
                raise ValueError("recorder_unavailable")
            end, windows = await runtime.recovery.query(
                recorder, read_statistics, entity, runtime.windows.units[entity], end, cutoff
            )
            payload, digest = await runtime.disk(self.stage, entity, end, windows)
        if payload is not None:
            if sha256(payload).hexdigest() != digest:
                raise ValueError("statistics_digest_mismatch")
            receipt = await runtime.client.request("POST", "/api/ingestion/statistics", payload)
            expected = {
                "protocol_version": POLICY,
                "source_id": runtime.binding.source_id,
                "epoch_key": runtime.binding.epoch_key,
                "entity_key": entity,
                "payload_sha256": digest,
                "processed": True,
            }
            if not isinstance(receipt, dict) or any(
                type(receipt.get(k)) is not type(v) or receipt[k] != v for k, v in expected.items()
            ):
                raise ValueError("invalid_statistics_receipt")
            await runtime.disk(self.acknowledge, entity, digest)
        self.cursors[entity] = end

    async def connect(self):
        catalogue = await self.runtime.client.catalogue()
        binding = self.runtime.binding
        if (
            catalogue["source_id"] != binding.source_id
            or binding.epoch_key not in catalogue["epochs"]
            or catalogue["storage_policy"].get("statistics_protocol") != POLICY
        ):
            raise ValueError("statistics_destination_unavailable")
        await self.runtime.disk(self.open)
        self.enabled = True

    async def run(self):
        retry = {}
        await self.runtime.disk(self.open)
        cutoff = 0
        for entity in self.entities:
            saved = await self.runtime.disk(self.load, entity)
            if saved is None or saved[1] is None:
                self.cursors[entity] = saved[0] if saved else 0
        while not self.runtime.stopping:
            if all(self.cursors.get(entity, -1) >= cutoff for entity in self.entities):
                await self.requested.wait()
                self.requested.clear()
                cutoff = self.cutoff()
            delay = 30
            for entity in self.entities:
                if self.cursors.get(entity, -1) >= cutoff or retry.get(entity, 0) > time.time():
                    continue
                try:
                    if not self.enabled:
                        await self.connect()
                        self.errors.pop("server", None)
                    await self.once(entity, cutoff)
                    self.errors.pop(entity, None)
                    if self.cursors[entity] < cutoff:
                        delay = 0.1
                except (
                    TransportError,
                    OSError,
                    sqlite3.Error,
                    RuntimeError,
                    ValueError,
                    KeyError,
                    TypeError,
                    OverflowError,
                ) as err:
                    code = err.code if isinstance(err, TransportError) else str(err)[:80]
                    if not self.enabled or isinstance(err, TransportError) and not err.blocked:
                        self.errors["server"] = code
                        self.enabled = False
                        delay = 60
                        break
                    self.errors[entity] = code
                    retry[entity] = time.time() + 300
                await asyncio.sleep(0.05)
            if any(self.cursors.get(entity, -1) < cutoff for entity in self.entities):
                await asyncio.sleep(delay)
