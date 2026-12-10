"""Five-minute sample summaries; live windows take precedence over Recorder fallback."""

import json
import time
from datetime import datetime
from decimal import Decimal, InvalidOperation, localcontext
from hashlib import sha256
from uuid import uuid4

from homeassistant.helpers.recorder import get_instance

from .protocol import Delivery, InvalidReceipt, encode
from .recovery import SETTLE_SECONDS, Recovery, first_timestamp, read_rows, report, timestamp

POLICY = "five-minute-sample-mean-v1"
SECONDS = 300


def add(windows, item, unit):
    observed = datetime.fromisoformat(item["timestamp"])
    if observed.tzinfo is None:
        raise ValueError("summary_timestamp_requires_timezone")
    start = int(observed.timestamp() // SECONDS) * SECONDS
    key = (item["entity_key"], start)
    window = windows.setdefault(
        key,
        {
            "entity_key": key[0],
            "starts_at": timestamp(start),
            "sample_count": 0,
            "numeric_count": 0,
            "value_sum": "0",
            "minimum": None,
            "maximum": None,
            "first_observed_at": item["timestamp"],
            "last_observed_at": item["timestamp"],
            "unit": unit,
        },
    )
    window["sample_count"] += 1
    for field, compare in (("first_observed_at", min), ("last_observed_at", max)):
        window[field] = compare(datetime.fromisoformat(window[field]), observed).isoformat()
    text = item["state"].strip()
    try:
        value = Decimal(text)
    except InvalidOperation:
        return
    if (
        item.get("unit") != unit
        or not value.is_finite()
        or len(text) > 100
        or abs(value.as_tuple().exponent) > 100
    ):
        return
    # Preserve sums exactly across the supported decimal exponent range...
    with localcontext() as context:
        context.prec = 512
        window["value_sum"] = str(Decimal(window["value_sum"]) + value)
    window["numeric_count"] += 1
    window["minimum"] = str(min(value, Decimal(window["minimum"] or value)))
    window["maximum"] = str(max(value, Decimal(window["maximum"] or value)))


def validate(binding, delivery, receipt):
    payload = json.loads(delivery.payload)
    expected = {
        "protocol_version": POLICY,
        "source_id": binding.source_id,
        "epoch_key": binding.epoch_key,
        "lane": payload["lane"],
        "stored": True,
        "window_count": len(payload["windows"]),
        "payload_sha256": sha256(delivery.payload).hexdigest(),
    }
    if not isinstance(receipt, dict) or any(
        type(receipt.get(k)) is not type(v) or receipt[k] != v for k, v in expected.items()
    ):
        raise InvalidReceipt("Receipt does not identify this summary delivery")
    try:
        if datetime.fromisoformat(receipt["generated_at"]) != datetime.fromisoformat(
            payload["generated_at"]
        ):
            raise InvalidReceipt("Summary generation does not match")
    except (ValueError, KeyError, TypeError) as err:
        raise InvalidReceipt("Invalid summary generation") from err


class WindowStore:
    def __init__(self, spool):
        self.spool = spool
        self.units = {}
        self.live_from = None

    def configure(self, policy, sensors):
        self.live_from = datetime.fromisoformat(policy["live_from"]).timestamp()
        self.units = {
            sensor["entity_key"]: "°C" if sensor["metric"] == "temperature" else "%"
            for sensor in sensors
        }
        with self.spool.connect() as db:
            db.executescript("""
                CREATE TABLE IF NOT EXISTS summary_live (
                    entity TEXT NOT NULL, start INTEGER NOT NULL, payload TEXT NOT NULL,
                    generation INTEGER NOT NULL DEFAULT 1, delivered INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY(entity,start)
                );
                CREATE TABLE IF NOT EXISTS summary_events (
                    key TEXT PRIMARY KEY, start INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS summary_history (
                    entity TEXT PRIMARY KEY, checkpoint TEXT NOT NULL, windows TEXT NOT NULL
                );
            """)
            db.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('window_policy',?)",
                (encode({"policy": policy, "sensors": sensors}).decode(),),
            )

    def restore(self):
        with self.spool.connect() as db:
            row = db.execute("SELECT value FROM metadata WHERE key='window_policy'").fetchone()
        if row:
            stored = json.loads(row[0])
            self.configure(stored["policy"], stored["sensors"])
            return stored["policy"]
        return None

    def append(self, rows):
        with self.spool.connect() as db:
            self._append(db, rows)

    def _append(self, db, rows):
        floor = db.execute("SELECT value FROM metadata WHERE key='summary_live_floor'").fetchone()
        earliest = max(self.live_from, float(floor[0]) if floor else self.live_from)
        windows = {}
        generations = {}
        for event_key, payload in rows:
            item = json.loads(payload)
            observed = datetime.fromisoformat(item["timestamp"]).timestamp()
            if observed < earliest:
                continue
            start = int(observed // SECONDS) * SECONDS
            if not db.execute(
                "INSERT OR IGNORE INTO summary_events VALUES (?,?)", (event_key, start)
            ).rowcount:
                continue
            key = (item["entity_key"], start)
            if key not in windows:
                previous = db.execute(
                    "SELECT payload,generation FROM summary_live WHERE entity=? AND start=?", key
                ).fetchone()
                generations[key] = previous[1] + 1 if previous else 1
                if previous:
                    windows[key] = json.loads(previous[0])
            add(windows, item, self.units[item["entity_key"]])
        for key, window in windows.items():
            db.execute(
                "INSERT INTO summary_live(entity,start,payload,generation) VALUES (?,?,?,?) "
                "ON CONFLICT(entity,start) DO UPDATE SET payload=excluded.payload,"
                "generation=excluded.generation",
                (*key, encode(window).decode(), generations[key]),
            )

    def migrate_pending(self):
        with self.spool.connect() as db:
            rows = db.execute(
                "SELECT event_key,payload FROM reports WHERE lane='live' "
                "AND julianday(json_extract(CAST(payload AS TEXT),'$.timestamp'))>=julianday(?) "
                "AND event_key NOT IN(SELECT key FROM summary_events) ORDER BY id LIMIT 1000",
                (timestamp(self.live_from),),
            ).fetchall()
            self._append(db, rows)
            # The transition is acknowledged by the server's explicit storage policy...
            db.executemany("DELETE FROM reports WHERE event_key=?", [(row[0],) for row in rows])
            return bool(rows)

    def stage_live(self, now):
        with self.spool.connect() as db:
            if db.execute(
                "SELECT 1 FROM outbox WHERE kind='live_windows' AND payload IS NOT NULL LIMIT 1"
            ).fetchone():
                return
            floor = int((now - 86400) // SECONDS) * SECONDS
            db.execute("DELETE FROM summary_live WHERE start<? AND delivered=generation", (floor,))
            db.execute(
                "DELETE FROM summary_events WHERE start<? AND NOT EXISTS(SELECT 1 FROM "
                "summary_live WHERE summary_live.start=summary_events.start)",
                (floor,),
            )
            oldest = db.execute("SELECT min(start) FROM summary_live").fetchone()[0]
            floor = min(floor, oldest) if oldest is not None else floor
            db.execute(
                "INSERT OR REPLACE INTO metadata VALUES ('summary_live_floor',?)", (str(floor),)
            )
            rows = db.execute(
                "SELECT * FROM summary_live WHERE start+300<=? AND generation>delivered "
                "ORDER BY start,entity LIMIT 500",
                (now - 2,),
            ).fetchall()
            if not rows:
                return
            windows = [json.loads(row["payload"]) for row in rows]
            self._enqueue(db, "live", windows, now)
            db.executemany(
                "UPDATE summary_live SET delivered=generation WHERE entity=? AND start=?",
                [(row["entity"], row["start"]) for row in rows],
            )

    def _enqueue(self, db, lane, windows, now):
        if windows:
            payload = encode(
                {
                    "protocol_version": POLICY,
                    "epoch_key": self.spool.binding.epoch_key,
                    "generated_at": timestamp(now),
                    "lane": lane,
                    "windows": windows,
                }
            )
            self.spool._enqueue(db, Delivery(str(uuid4()), f"{lane}_windows", payload))

    def checkpoint(self, entity):
        with self.spool.connect() as db:
            row = db.execute(
                "SELECT checkpoint FROM summary_history WHERE entity=?", (entity,)
            ).fetchone()
            return json.loads(row[0]) if row else None

    def save_history(self, entity, previous, checkpoint, items, now):
        with self.spool.connect() as db:
            row = db.execute("SELECT * FROM summary_history WHERE entity=?", (entity,)).fetchone()
            if (json.loads(row["checkpoint"]) if row else None) != previous:
                raise ValueError("summary_checkpoint_changed")
            windows = {
                (w["entity_key"], int(datetime.fromisoformat(w["starts_at"]).timestamp())): w
                for w in (json.loads(row["windows"]) if row else [])
            }
            for item in items:
                add(windows, item, self.units[entity])
            if checkpoint["completed"]:
                self._enqueue(db, "history", list(windows.values()), now)
                windows = {}
            db.execute(
                "INSERT OR REPLACE INTO summary_history VALUES (?,?,?)",
                (entity, encode(checkpoint).decode(), encode(list(windows.values())).decode()),
            )


class WindowRecovery(Recovery):
    async def once(self, entity):
        recorder = get_instance(self.hass)
        if not recorder.recording or (
            recorder.entity_filter and not recorder.entity_filter(entity)
        ):
            raise ValueError("recorder_disabled_or_entity_excluded")
        store = self.runtime.windows
        previous = await self.runtime.disk(store.checkpoint, entity)
        safe_end = int((time.time() - SETTLE_SECONDS) // SECONDS) * SECONDS
        if previous is None or previous["completed"]:
            first = (
                previous["to"] if previous else await self.query(recorder, first_timestamp, entity)
            )
            start = int((first if first is not None else safe_end - 21600) // SECONDS) * SECONDS
            if start >= safe_end:
                return False
            checkpoint = {
                "from": start,
                "to": min(start + 21600, safe_end),
                "cursor": None,
                "completed": False,
            }
        else:
            checkpoint = dict(previous)
        rows = await self.query(
            recorder, read_rows, entity, checkpoint["from"], checkpoint["to"], checkpoint["cursor"]
        )
        page = rows[:100]
        if page:
            checkpoint["cursor"] = {
                "timestamp": page[-1]["last_updated_ts"],
                "state_id": page[-1]["state_id"],
            }
        checkpoint["completed"] = len(rows) <= 100
        await self.runtime.disk(
            store.save_history,
            entity,
            previous,
            checkpoint,
            [report(entity, row) for row in page],
            time.time(),
        )
        return True
