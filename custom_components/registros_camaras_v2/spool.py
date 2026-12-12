"""Transactional local custody. All methods run in Home Assistant's executor."""

import json
import sqlite3
import time
from contextlib import contextmanager
from datetime import UTC, datetime
from hashlib import sha256
from pathlib import Path
from uuid import uuid4

from .const import (
    LANES,
    MAX_BATCH_BYTES,
    MAX_BATCH_ITEMS,
    MAX_HISTORY_BYTES,
    MAX_PENDING_BYTES,
)
from .protocol import (
    Batch,
    Binding,
    Delivery,
    encode,
    envelope,
    validate_delivery,
    validate_receipt,
)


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
            version = db.execute("PRAGMA user_version").fetchone()[0]
            if version not in (0, 1, 2):
                raise ValueError("Unsupported spool version")
            db.executescript("""
                CREATE TABLE IF NOT EXISTS metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS batches (
                    key TEXT PRIMARY KEY, lane TEXT NOT NULL, payload BLOB,
                    digest TEXT NOT NULL, item_count INTEGER NOT NULL,
                    state TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0,
                    next_attempt REAL NOT NULL DEFAULT 0, error TEXT, receipt TEXT,
                    created_at REAL NOT NULL, acknowledged_at REAL
                );
                CREATE INDEX IF NOT EXISTS batches_due ON batches(lane, state, next_attempt);
                CREATE TABLE IF NOT EXISTS reports (
                    id INTEGER PRIMARY KEY, event_key TEXT NOT NULL UNIQUE,
                    lane TEXT NOT NULL, payload BLOB NOT NULL, digest TEXT NOT NULL,
                    created_at REAL NOT NULL,
                    batch_key TEXT REFERENCES batches(key), error TEXT
                );
                CREATE INDEX IF NOT EXISTS reports_pending ON reports(lane, batch_key, id);
                CREATE TABLE IF NOT EXISTS capture_events (
                    id INTEGER PRIMARY KEY, at REAL NOT NULL,
                    kind TEXT NOT NULL, details TEXT NOT NULL, delivery_key TEXT
                );
                CREATE TABLE IF NOT EXISTS recovery_state (
                    entity TEXT PRIMARY KEY, checkpoint TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS outbox (
                    id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE,
                    kind TEXT NOT NULL, payload BLOB, digest TEXT NOT NULL,
                    state TEXT NOT NULL DEFAULT 'pending', receipt TEXT,
                    error TEXT, next_attempt REAL NOT NULL DEFAULT 0,
                    acknowledged_at REAL
                );
                CREATE INDEX IF NOT EXISTS outbox_pending ON outbox(kind,state,id);
                PRAGMA user_version=2;
            """)
            if "delivery_key" not in {
                row[1] for row in db.execute("PRAGMA table_info(capture_events)")
            }:
                db.execute("ALTER TABLE capture_events ADD COLUMN delivery_key TEXT")
            identity = db.execute("SELECT value FROM metadata WHERE key='binding'").fetchone()
            if identity is not None and identity[0] != self.binding.identity():
                raise ValueError("Pending custody belongs to a different destination or epoch")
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
                "report_blocked": "storage_error",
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
        if len(delivery.payload) > MAX_BATCH_BYTES:
            raise ValueError("Recovery delivery exceeds transport limit")
        used = db.execute(
            "SELECT coalesce(sum(length(payload)),0) FROM outbox WHERE kind=?", (delivery.kind,)
        ).fetchone()[0]
        maximum = (
            MAX_HISTORY_BYTES
            if delivery.kind in ("history_page", "history_windows")
            else 8 * 1024 * 1024
        )
        if delivery.kind == "history_page":
            reports = dict(
                db.execute(
                    "SELECT lane,coalesce(sum(length(payload)),0) FROM reports GROUP BY lane"
                )
            )
            review = dict(
                db.execute(
                    "SELECT lane,coalesce(sum(length(payload)),0) FROM batches "
                    "WHERE state='review' GROUP BY lane"
                )
            )
            if (
                used + sum(reports.values()) + sum(review.values()) + len(delivery.payload)
                > MAX_PENDING_BYTES
            ):
                raise CapacityError()
            used += reports.get("history", 0) + review.get("history", 0)
        if used + len(delivery.payload) > maximum:
            raise CapacityError()
        db.execute(
            "INSERT INTO outbox(key,kind,payload,digest) VALUES (?,?,?,?)",
            (delivery.key, delivery.kind, delivery.payload, sha256(delivery.payload).hexdigest()),
        )

    def checkpoint(self, entity):
        with self.connect() as db:
            row = db.execute(
                "SELECT checkpoint FROM recovery_state WHERE entity=?", (entity,)
            ).fetchone()
            return json.loads(row[0]) if row else None

    def save_page(self, entity, previous, checkpoint, payload):
        page = json.loads(payload)
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                "SELECT checkpoint FROM recovery_state WHERE entity=?", (entity,)
            ).fetchone()
            if (json.loads(row[0]) if row else None) != previous:
                raise ValueError("Recovery checkpoint changed during query")
            self._enqueue(db, Delivery(page["page_key"], "history_page", payload))
            db.execute(
                "INSERT OR REPLACE INTO recovery_state VALUES (?,?)",
                (entity, encode(checkpoint).decode()),
            )

    def next_delivery(self, kind, now):
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            if kind == "capture_event":
                self._stage_events(db)
            # Keep pages ordered so a later checkpoint cannot bypass a blocked predecessor...
            row = db.execute(
                "SELECT * FROM outbox WHERE kind=? AND state IN ('pending','blocked') "
                "ORDER BY id LIMIT 1",
                (kind,),
            ).fetchone()
            if row is None or row["state"] == "blocked" or row["next_attempt"] > now:
                return None
            if sha256(row["payload"]).hexdigest() != row["digest"]:
                raise ValueError("Recovery delivery integrity check failed")
            return Delivery(row["key"], kind, row["payload"])

    def acknowledge_delivery(self, delivery, receipt):
        review = validate_delivery(self.binding, delivery, receipt)
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute(
                "SELECT payload,state FROM outbox WHERE key=?", (delivery.key,)
            ).fetchone()
            if row is None or row["state"] != "pending" or row["payload"] != delivery.payload:
                raise ValueError("Recovery receipt does not match pending custody")
            db.execute(
                "UPDATE outbox SET state=?,receipt=?,payload=?,acknowledged_at=?,error=NULL "
                "WHERE key=?",
                (
                    "review" if review else "acknowledged",
                    encode(receipt).decode(),
                    delivery.payload if review else None,
                    time.time(),
                    delivery.key,
                ),
            )

    def fail_delivery(self, delivery, error, retry_at):
        with self.connect() as db:
            db.execute(
                "UPDATE outbox SET state=?,error=?,next_attempt=? WHERE key=? AND state='pending'",
                ("blocked" if retry_at is None else "pending", error, retry_at or 0, delivery.key),
            )

    def event(self, kind, details):
        with self.connect() as db:
            self._event(db, kind, details)

    def append(self, reports: list[tuple[str, bytes]], lane="live"):
        if lane not in LANES:
            raise ValueError("Invalid lane")
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            new_reports = []
            for key, payload in reports:
                previous = db.execute(
                    "SELECT payload FROM reports WHERE event_key=?", (key,)
                ).fetchone()
                if previous is not None:
                    if previous[0] != payload:
                        raise ValueError("Local report identity reused")
                    continue
                new_reports.append((key, payload))
            totals = dict(
                db.execute(
                    "SELECT lane, coalesce(sum(length(payload)),0) FROM reports GROUP BY lane"
                )
            )
            review = dict(
                db.execute(
                    "SELECT lane,coalesce(sum(length(payload)),0) FROM batches "
                    "WHERE state='review' GROUP BY lane"
                )
            )
            review_bytes = sum(review.values())
            recovery_bytes = db.execute(
                "SELECT coalesce(sum(length(payload)),0) FROM outbox WHERE kind='history_page'"
            ).fetchone()[0]
            incoming = sum(len(payload) for _, payload in new_reports)
            if sum(totals.values()) + review_bytes + recovery_bytes + incoming > MAX_PENDING_BYTES:
                raise CapacityError()
            if (
                lane == "history"
                and totals.get("history", 0) + review.get("history", 0) + recovery_bytes + incoming
                > MAX_HISTORY_BYTES
            ):
                raise CapacityError()
            for key, payload in new_reports:
                db.execute(
                    "INSERT INTO reports(event_key,lane,payload,digest,created_at) "
                    "VALUES (?,?,?,?,?)",
                    (key, lane, payload, sha256(payload).hexdigest(), time.time()),
                )

    def next_batch(self, lane: str, now: float) -> Batch | None:
        if lane not in LANES:
            raise ValueError("Invalid lane")
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            existing = db.execute(
                """
                SELECT * FROM batches WHERE lane=? AND state='pending' AND next_attempt<=?
                ORDER BY created_at, key LIMIT 1
            """,
                (lane, now),
            ).fetchone()
            if existing is not None:
                if sha256(existing["payload"]).hexdigest() != existing["digest"]:
                    raise ValueError("Stored batch failed its integrity check")
                return Batch(
                    existing["key"],
                    lane,
                    existing["payload"],
                    existing["item_count"],
                    existing["attempts"],
                )
            rows = db.execute(
                """
                SELECT id,payload,digest FROM reports
                WHERE lane=? AND batch_key IS NULL AND error IS NULL
                ORDER BY id LIMIT ?
            """,
                (lane, MAX_BATCH_ITEMS),
            ).fetchall()
            key = str(uuid4())
            reports, ids = [], []
            header_size = len(envelope(self.binding, key, lane, []))
            size = header_size
            for row in rows:
                if sha256(row["payload"]).hexdigest() != row["digest"]:
                    raise ValueError("Stored report failed its integrity check")
                if header_size + len(row["payload"]) > MAX_BATCH_BYTES:
                    db.execute(
                        "UPDATE reports SET error='report_too_large' WHERE id=?", (row["id"],)
                    )
                    self._event(db, "report_blocked", {"reason": "report_too_large"})
                    continue
                extra = len(row["payload"]) + bool(reports)
                if size + extra > MAX_BATCH_BYTES:
                    break
                size += extra
                reports.append(row["payload"])
                ids.append(row["id"])
            if not reports:
                return None
            payload = envelope(self.binding, key, lane, reports)
            db.execute(
                """
                INSERT INTO batches(key,lane,payload,digest,item_count,created_at)
                VALUES (?,?,?,?,?,?)
            """,
                (key, lane, payload, sha256(payload).hexdigest(), len(reports), now),
            )
            db.executemany("UPDATE reports SET batch_key=? WHERE id=?", [(key, i) for i in ids])
            return Batch(key, lane, payload, len(reports))

    def acknowledge(self, batch: Batch, receipt: dict):
        review = validate_receipt(self.binding, batch, receipt)
        with self.connect() as db:
            db.execute("BEGIN IMMEDIATE")
            stored = db.execute(
                "SELECT payload,state FROM batches WHERE key=?", (batch.key,)
            ).fetchone()
            if stored is None or stored["state"] != "pending" or stored["payload"] != batch.payload:
                raise ValueError("Receipt does not match pending custody")
            db.execute(
                """
                UPDATE batches SET state=?,receipt=?,acknowledged_at=?,error=NULL,payload=?
                WHERE key=?
            """,
                (
                    "review" if review else "acknowledged",
                    encode(receipt).decode(),
                    time.time(),
                    batch.payload if review else None,
                    batch.key,
                ),
            )
            db.execute("DELETE FROM reports WHERE batch_key=?", (batch.key,))

    def fail(self, batch: Batch, error: str, retry_at: float | None):
        with self.connect() as db:
            db.execute(
                """
                UPDATE batches SET state=?,error=?,attempts=attempts+1,next_attempt=?
                WHERE key=? AND state='pending'
            """,
                ("blocked" if retry_at is None else "pending", error, retry_at or 0, batch.key),
            )

    def retry_blocked(self):
        with self.connect() as db:
            db.execute(
                "UPDATE batches SET state='pending',next_attempt=0 "
                "WHERE state IN ('blocked','pending')"
            )
            db.execute(
                "UPDATE outbox SET state='pending',next_attempt=0 "
                "WHERE state IN ('blocked','pending')"
            )
            self._event(db, "manual_retry", {})

    def status(self) -> dict:
        with self.connect() as db:
            counts = dict(db.execute("SELECT state,count(*) FROM batches GROUP BY state"))
            queued, size, oldest = db.execute(
                "SELECT count(*),coalesce(sum(length(payload)),0),min(created_at) FROM reports"
            ).fetchone()
            blocked_reports = db.execute(
                "SELECT count(*) FROM reports WHERE error IS NOT NULL"
            ).fetchone()[0]
            gaps = db.execute(
                "SELECT count(*) FROM capture_events "
                "WHERE kind IN ('capture_gap','unclean_shutdown')"
            ).fetchone()[0]
            last_ack = db.execute(
                "SELECT max(acknowledged_at) FROM (SELECT acknowledged_at FROM batches "
                "UNION ALL SELECT acknowledged_at FROM outbox)"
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
                row[0]: json.loads(row[1]) for row in db.execute("SELECT * FROM recovery_state")
            }
            deliveries = [
                dict(row)
                for row in db.execute(
                    "SELECT kind,state,count(*) AS count,error FROM outbox "
                    "WHERE state IN ('pending','blocked','review') GROUP BY kind,state,error"
                )
            ]
            return {
                "pending_reports": queued,
                "pending_bytes": size,
                "oldest_pending": oldest,
                "blocked_batches": counts.get("blocked", 0),
                "review_batches": counts.get("review", 0),
                "blocked_reports": blocked_reports,
                "gap_events": gaps,
                "last_ack": last_ack,
                "pending_recovery_deliveries": recovery.get("pending", 0) + unqueued_events,
                "blocked_recovery_deliveries": recovery.get("blocked", 0),
                "review_recovery_deliveries": recovery.get("review", 0),
                "recovery_delivery_errors": delivery_errors,
                "recovery_checkpoints": checkpoints,
                "delivery_queues": deliveries,
            }

    def close(self):
        with self.connect() as db:
            self._event(db, "capture_stopped", {})
            db.execute("UPDATE metadata SET value='0' WHERE key='dirty'")
        with self.connect() as db:
            db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
