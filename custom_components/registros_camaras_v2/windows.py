"""Five-minute sample summaries; live windows take precedence over Recorder fallback."""

import json
from datetime import datetime
from decimal import Decimal, InvalidOperation, localcontext
from hashlib import sha256
from uuid import uuid4

from .protocol import Delivery, InvalidReceipt, encode
from .recovery import timestamp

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

    def configure(self, sensors):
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
                CREATE TABLE IF NOT EXISTS recovery_requests (
                    entity TEXT NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
                    PRIMARY KEY(entity,start,end)
                );
                CREATE TABLE IF NOT EXISTS quality_checks (
                    start INTEGER PRIMARY KEY, retry_at INTEGER NOT NULL
                );
            """)

    def request_period(self, entity, start, end):
        with self.spool.connect() as db:
            db.executemany(
                "INSERT OR IGNORE INTO recovery_requests VALUES (?,?,?)",
                [(entity, t, min(t + 21600, end)) for t in range(start, end, 21600)],
            )

    def review_periods(self, end, floor):
        with self.spool.connect() as db:
            row = db.execute("SELECT value FROM metadata WHERE key='quality_end'").fetchone()
            previous = int(row[0]) if row else floor
            start = max(previous, floor)
            if previous // 86400 != end // 86400:
                start = min(start, end - 48 * 3600)
            due = {
                row[0]
                for row in db.execute("SELECT start FROM quality_checks WHERE retry_at<=?", (end,))
            }
            periods = due.copy()
            if start < end:
                periods.update(range(start // 21600 * 21600, end, 21600))
            return [
                (t if t in due else max(start, t), min(t + 21600, end))
                for t in sorted(periods)
                if t < end
            ]

    def reviewed(self, start, now, requests):
        with self.spool.connect() as db:
            block = start // 21600 * 21600
            if block == start:
                db.execute("DELETE FROM quality_checks WHERE start=?", (block,))
            if requests:
                db.execute("INSERT OR IGNORE INTO quality_checks VALUES (?,?)", (block, now + 3600))
                db.executemany("INSERT OR IGNORE INTO recovery_requests VALUES (?,?,?)", requests)

    def finish_review(self, end):
        with self.spool.connect() as db:
            db.execute("INSERT OR REPLACE INTO metadata VALUES ('quality_end',?)", (str(end),))

    def append(self, rows):
        with self.spool.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            self._append(db, rows)

    def _append(self, db, rows):
        floor = db.execute("SELECT value FROM metadata WHERE key='summary_live_floor'").fetchone()
        earliest = float(floor[0]) if floor else float("-inf")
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

    def stage_live(self, now):
        with self.spool.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if db.execute(
                "SELECT 1 FROM outbox WHERE kind='live_windows' AND rejections=0 LIMIT 1"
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

    def recorder_failure(self, entity, error, start, end, now):
        with self.spool.connect() as db:
            db.execute(
                "INSERT INTO recorder_failures VALUES (?,?,1,?,?,?) "
                "ON CONFLICT(entity) DO UPDATE SET error=excluded.error,attempts=attempts+1,"
                "start=coalesce(excluded.start,start),end=coalesce(excluded.end,end),"
                "next_attempt=?+min(900,60 << min(attempts,4))",
                (entity, error, now + 60, start, end, now),
            )

    def recovery_page(self, entity, now):
        with self.spool.connect() as db:
            failure = db.execute(
                "SELECT * FROM recorder_failures WHERE entity=?", (entity,)
            ).fetchone()
            if failure and failure["next_attempt"] > now:
                return None
            previous = self._checkpoint(db, entity)
            if previous and not previous["completed"]:
                return previous, dict(previous)
            if failure and failure["start"] is not None:
                return previous, {"from": failure["start"], "to": failure["end"], "cursor": None}
            request = db.execute(
                "SELECT start,end FROM recovery_requests WHERE entity=? ORDER BY start LIMIT 1",
                (entity,),
            ).fetchone()
            if request:
                return previous, {"from": request[0], "to": request[1], "cursor": None}
            return None

    def checkpoint(self, entity):
        with self.spool.connect() as db:
            return self._checkpoint(db, entity)

    @staticmethod
    def _checkpoint(db, entity):
        row = db.execute(
            "SELECT checkpoint FROM summary_history WHERE entity=?", (entity,)
        ).fetchone()
        return json.loads(row[0]) if row else None

    def save_history(self, entity, previous, checkpoint, items, now):
        with self.spool.connect() as db:
            db.execute("BEGIN IMMEDIATE")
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
                db.execute(
                    "DELETE FROM recovery_requests WHERE entity=? AND start=? AND end=?",
                    (entity, checkpoint["from"], checkpoint["to"]),
                )
                checkpoint["empty_windows"] = (
                    checkpoint["to"] - checkpoint["from"]
                ) // SECONDS - len(windows)
                checkpoint["invalid_windows"] = sum(
                    w["numeric_count"] != w["sample_count"] for w in windows.values()
                )
                windows = {}
            db.execute("DELETE FROM recorder_failures WHERE entity=?", (entity,))
            db.execute(
                "INSERT OR REPLACE INTO summary_history VALUES (?,?,?)",
                (entity, encode(checkpoint).decode(), encode(list(windows.values())).decode()),
            )
