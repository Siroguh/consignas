"""Transactional local custody. All methods run in Home Assistant's executor."""

import json
import sqlite3
import time
from contextlib import contextmanager
from datetime import UTC, datetime
from hashlib import sha256
from pathlib import Path
from uuid import uuid4

from .const import MAX_DELIVERY_BYTES, MAX_HISTORY_BYTES
from .protocol import Binding, Delivery, encode, validate_delivery

REJECTED_RETRIES = (300, 1800, 21600)


class CapacityError(Exception):
    """Keep the incoming reports until space is available."""


class Spool:
    def __init__(self, path: Path, binding: Binding):
        self.path = path
        self.binding = binding

    @contextmanager
    def connect(self):
        db = sqlite3.connect(self.path, timeout=10)
        db.row_factory = sqlite3.Row
        try:
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("PRAGMA synchronous=FULL")
            with db:
                yield db
        finally:
            db.close()

    def open(self):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with self.connect() as db:
            db.execute("PRAGMA journal_mode=WAL")
            db.executescript("""
                CREATE TABLE IF NOT EXISTS metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS capture_events (
                    id INTEGER PRIMARY KEY, at REAL NOT NULL,
                    kind TEXT NOT NULL, details TEXT NOT NULL, delivery_key TEXT
                );
                CREATE TABLE IF NOT EXISTS outbox (
                    id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL, payload BLOB, digest TEXT NOT NULL,
                    state TEXT NOT NULL DEFAULT 'pending',
                    error TEXT, next_attempt REAL NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS outbox_pending ON outbox(kind,state,id);
                CREATE TABLE IF NOT EXISTS recorder_failures (
                    entity TEXT PRIMARY KEY, error TEXT NOT NULL, attempts INTEGER NOT NULL,
                    next_attempt REAL NOT NULL, start INTEGER, end INTEGER
                );
            """)
            identity = db.execute("SELECT value FROM metadata WHERE key='binding'").fetchone()
            if identity is not None and identity[0] != self.binding.identity():
                raise ValueError("Pending custody belongs to a different destination or epoch")
            db.execute("BEGIN IMMEDIATE")
            if not any(row[1] == "rejections" for row in db.execute("PRAGMA table_info(outbox)")):
                db.execute("ALTER TABLE outbox ADD COLUMN rejections INTEGER NOT NULL DEFAULT 0")
                db.execute(
                    "UPDATE outbox SET state='pending',next_attempt=0 "
                    "WHERE kind IN ('history_windows','live_windows') AND state='blocked'"
                )
            if db.execute("SELECT 1 FROM sqlite_schema WHERE name='reports'").fetchone():
                if (
                    db.execute("SELECT 1 FROM reports LIMIT 1").fetchone()
                    or db.execute(
                        "SELECT 1 FROM batches WHERE state!='acknowledged' UNION ALL "
                        "SELECT 1 FROM outbox WHERE kind='history_page' AND state!='acknowledged'"
                    ).fetchone()
                ):
                    raise ValueError("Unconfirmed measurements in local storage")
                db.execute(
                    "DELETE FROM capture_events "
                    "WHERE kind NOT IN ('capture_gap','unclean_shutdown') "
                    "AND delivery_key IN (SELECT key FROM outbox WHERE state='acknowledged')"
                )
                db.execute("DELETE FROM outbox WHERE state='acknowledged'")
                db.execute("ALTER TABLE outbox DROP COLUMN receipt")
                db.execute("ALTER TABLE outbox DROP COLUMN acknowledged_at")
                db.execute("DELETE FROM metadata WHERE key='window_policy'")
                db.execute("DROP TABLE reports")
                db.execute("DROP TABLE batches")
                db.execute("DROP TABLE recovery_state")
            db.execute(
                "INSERT OR IGNORE INTO metadata VALUES ('binding', ?)", (self.binding.identity(),)
            )
            dirty = db.execute("SELECT value FROM metadata WHERE key='dirty'").fetchone()
            if dirty is not None and dirty[0] == "1":
                self._event(db, "unclean_shutdown", {"possible_memory_gap": True})
            db.execute("INSERT OR REPLACE INTO metadata VALUES ('dirty', '1')")
            self._event(db, "capture_started", {})

    def _event(self, db, kind, details):
        db.execute(
            "INSERT INTO capture_events(at, kind, details) VALUES (?, ?, ?)",
            (time.time(), kind, encode(details).decode()),
        )

    def _stage_events(self, db):
        rows = db.execute(
            "SELECT * FROM capture_events WHERE delivery_key IS NULL ORDER BY id LIMIT 100"
        ).fetchall()
        for row in rows:
            remote_kind = {
                "capture_started": "capture_resumed",
                "capture_stopped": "capture_paused",
                "unclean_shutdown": "source_restart",
                "capture_gap": "history_limitation",
                "manual_retry": "capture_resumed",
            }.get(row["kind"], row["kind"])
            key = str(uuid4())
            payload = encode(
                {
                    "protocol_version": "1",
                    "epoch_key": self.binding.epoch_key,
                    "event_key": key,
                    "kind": remote_kind,
                    "reported_at": datetime.fromtimestamp(row["at"], UTC).isoformat(),
                    "details": {"local_kind": row["kind"], **json.loads(row["details"])},
                }
            )
            try:
                self._enqueue(db, Delivery(key, "capture_event", payload))
            except CapacityError:
                break
            db.execute("UPDATE capture_events SET delivery_key=? WHERE id=?", (key, row["id"]))

    @staticmethod
    def _enqueue(db, delivery):
        if len(delivery.payload) > MAX_DELIVERY_BYTES:
            raise ValueError("Recovery delivery exceeds transport limit")
        used = db.execute(
            "SELECT coalesce(sum(length(payload)),0) FROM outbox WHERE kind=?", (delivery.kind,)
        ).fetchone()[0]
        maximum = MAX_HISTORY_BYTES if delivery.kind == "history_windows" else 8 * 1024 * 1024
        if used + len(delivery.payload) > maximum:
            raise CapacityError()
        db.execute(
            "INSERT INTO outbox(key,kind,payload,digest) VALUES (?,?,?,?)",
            (delivery.key, delivery.kind, delivery.payload, sha256(delivery.payload).hexdigest()),
        )

    def next_delivery(self, kind, now):
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if kind == "capture_event":
                self._stage_events(db)
            # A rejected summary must not stop unrelated windows. Keep transport
            # backoff at the head of the queue during an outage.
            row = db.execute(
                "SELECT * FROM outbox WHERE kind=? AND (kind='capture_event' OR "
                "(state='pending' AND (rejections=0 OR next_attempt<=?))) ORDER BY id LIMIT 1",
                (kind, now),
            ).fetchone()
            if row is None or row["state"] == "blocked" or row["next_attempt"] > now:
                return None
            if sha256(row["payload"]).hexdigest() != row["digest"]:
                raise ValueError("Recovery delivery integrity check failed")
            return Delivery(row["key"], kind, row["payload"])

    def acknowledge_delivery(self, delivery, receipt):
        validate_delivery(self.binding, delivery, receipt)
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                "SELECT payload,state FROM outbox WHERE key=?", (delivery.key,)
            ).fetchone()
            if row is None or row["state"] != "pending" or row["payload"] != delivery.payload:
                raise ValueError("Recovery receipt does not match pending custody")
            db.execute("DELETE FROM outbox WHERE key=?", (delivery.key,))
            db.execute("INSERT OR REPLACE INTO metadata VALUES ('last_ack',?)", (str(time.time()),))
            db.execute(
                "DELETE FROM capture_events WHERE delivery_key=? "
                "AND kind NOT IN ('capture_gap','unclean_shutdown')",
                (delivery.key,),
            )

    def fail_delivery(self, delivery, error, retry_at):
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if retry_at is None and delivery.kind in ("history_windows", "live_windows"):
                row = db.execute(
                    "UPDATE outbox SET rejections=rejections+1 WHERE key=? AND state='pending' "
                    "RETURNING rejections",
                    (delivery.key,),
                ).fetchone()
                if row and row[0] <= len(REJECTED_RETRIES):
                    retry_at = time.time() + REJECTED_RETRIES[row[0] - 1]
            db.execute(
                "UPDATE outbox SET state=?,error=?,next_attempt=? WHERE key=? AND state='pending'",
                ("blocked" if retry_at is None else "pending", error, retry_at or 0, delivery.key),
            )

    def event(self, kind, details):
        with self.connect() as db:
            self._event(db, kind, details)

    def retry_blocked(self):
        with self.connect() as db:
            db.execute(
                "UPDATE outbox SET state='pending',next_attempt=0,rejections=0 "
                "WHERE state IN ('blocked','pending')"
            )
            db.execute("UPDATE recorder_failures SET next_attempt=0")
            self._event(db, "manual_retry", {})

    def status(self) -> dict:
        with self.connect() as db:
            gaps = db.execute(
                "SELECT count(*) FROM capture_events "
                "WHERE kind IN ('capture_gap','unclean_shutdown')"
            ).fetchone()[0]
            recovery = dict(db.execute("SELECT state,count(*) FROM outbox GROUP BY state"))
            delivery_errors = [
                row[0]
                for row in db.execute(
                    "SELECT DISTINCT error FROM outbox WHERE state IN ('pending','blocked') "
                    "AND error IS NOT NULL"
                )
            ]
            unqueued_events = db.execute(
                "SELECT count(*) FROM capture_events WHERE delivery_key IS NULL"
            ).fetchone()[0]
            checkpoints = {
                row[0]: json.loads(row[1])
                for row in db.execute("SELECT entity,checkpoint FROM summary_history")
            }
            deliveries = [
                dict(row)
                for row in db.execute(
                    "SELECT kind,state,count(*) AS count,error FROM outbox "
                    "WHERE state IN ('pending','blocked') GROUP BY kind,state,error"
                )
            ]
            last_ack = db.execute("SELECT value FROM metadata WHERE key='last_ack'").fetchone()
            failures = {
                row["entity"]: dict(row) for row in db.execute("SELECT * FROM recorder_failures")
            }
            rejected = [
                dict(row)
                for row in db.execute(
                    "SELECT kind,state,error,rejections,next_attempt,"
                    "json_extract(CAST(payload AS TEXT),'$.windows[0].starts_at') AS first_window,"
                    "json_extract(CAST(payload AS TEXT),'$.windows[#-1].starts_at') AS last_window,"
                    "CASE WHEN kind='history_windows' THEN "
                    "json_extract(CAST(payload AS TEXT),'$.windows[0].entity_key') END AS entity "
                    "FROM outbox WHERE rejections>0 AND json_valid(CAST(payload AS TEXT)) "
                    "ORDER BY id LIMIT 10"
                )
            ]
            return {
                "recorder_failures": failures,
                "rejected_batches": rejected,
                "open_windows": db.execute(
                    "SELECT count(*) FROM summary_live WHERE generation>delivered"
                ).fetchone()[0],
                "gap_events": gaps,
                "last_ack": float(last_ack[0]) if last_ack else None,
                "pending_deliveries": recovery.get("pending", 0) + unqueued_events,
                "blocked_deliveries": recovery.get("blocked", 0),
                "delivery_errors": delivery_errors,
                "recovery_checkpoints": checkpoints,
                "delivery_queues": deliveries,
            }

    def close(self):
        with self.connect() as db:
            self._event(db, "capture_stopped", {})
            db.execute("UPDATE metadata SET value='0' WHERE key='dirty'")
        with self.connect() as db:
            db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
