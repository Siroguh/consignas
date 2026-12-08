"""Bounded Recorder queries and atomic, restartable page custody."""

import json
import time
from datetime import UTC, datetime
from hashlib import sha256
from uuid import uuid4

from homeassistant.helpers.recorder import get_instance, session_scope

from .const import MAX_BATCH_BYTES, MAX_BATCH_ITEMS
from .protocol import encode

NOTE = (
    "Recorder retained state-change rows only; repeated unchanged reports, excluded entities, "
    "purged rows and downtime may be absent. Empty pages do not prove sensor coverage. "
    "Original state IDs and timestamps are retained; live and Recorder identities are distinct."
)
WINDOW_SECONDS = 6 * 3600
SETTLE_SECONDS = 120


def timestamp(seconds):
    return datetime.fromtimestamp(seconds, UTC).isoformat()


def first_timestamp(hass, entity):
    from homeassistant.components.recorder.db_schema import States, StatesMeta
    from sqlalchemy import select

    with session_scope(hass=hass, read_only=True) as session:
        return session.scalar(
            select(States.last_updated_ts)
            .join(StatesMeta)
            .where(StatesMeta.entity_id == entity, States.last_updated_ts.is_not(None))
            .order_by(States.last_updated_ts, States.state_id)
            .limit(1)
        )


def read_rows(hass, entity, start, end, cursor):
    from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
    from sqlalchemy import and_, or_, select

    query = (
        select(
            States.state_id,
            States.state,
            States.last_updated_ts,
            States.last_changed_ts,
            States.last_reported_ts,
            States.context_id_bin,
            StateAttributes.shared_attrs,
        )
        .join(StatesMeta)
        .outerjoin(StateAttributes)
    )
    query = query.where(
        StatesMeta.entity_id == entity,
        States.last_updated_ts >= start,
        States.last_updated_ts < end,
    )
    if cursor:
        query = query.where(
            or_(
                States.last_updated_ts > cursor["timestamp"],
                and_(
                    States.last_updated_ts == cursor["timestamp"],
                    States.state_id > cursor["state_id"],
                ),
            )
        )
    query = query.order_by(States.last_updated_ts, States.state_id).limit(MAX_BATCH_ITEMS + 1)
    with session_scope(hass=hass, read_only=True) as session:
        return [dict(row._mapping) for row in session.execute(query)]


def report(entity, row):
    raw_attributes = row["shared_attrs"]
    attributes = json.loads(raw_attributes) if raw_attributes else {}
    if not isinstance(attributes, dict):
        raise ValueError("recorder_attributes_not_an_object")
    identity = [
        row["state_id"],
        row["last_updated_ts"],
        row["context_id_bin"].hex() if row["context_id_bin"] else None,
    ]
    return {
        "entity_key": entity,
        "namespace": "ha-recorder-v1",
        "event_key": sha256(encode(identity)).hexdigest(),
        "state": row["state"] if row["state"] is not None else "",
        "unit": attributes.get("unit_of_measurement"),
        "timestamp": timestamp(row["last_updated_ts"]),
        "attributes": attributes,
        "recorder": {
            "state_id": row["state_id"],
            "last_updated_ts": row["last_updated_ts"],
            "last_changed_ts": row["last_changed_ts"],
            "last_reported_ts": row["last_reported_ts"],
            "context_id": identity[2],
            "raw_attributes": raw_attributes,
        },
    }


class Recovery:
    def __init__(self, runtime):
        self.runtime = runtime
        self.hass = runtime.hass

    async def query(self, recorder, function, *args):
        from sqlalchemy.exc import SQLAlchemyError

        try:
            return await recorder.async_add_executor_job(function, self.hass, *args)
        except SQLAlchemyError as err:
            raise RuntimeError("recorder_query_failed") from err

    async def once(self, entity):
        recorder = get_instance(self.hass)
        if not recorder.recording or (
            recorder.entity_filter and not recorder.entity_filter(entity)
        ):
            raise ValueError("recorder_disabled_or_entity_excluded")
        previous = await self.runtime.disk(self.runtime.spool.checkpoint, entity)
        safe_end = time.time() - SETTLE_SECONDS
        if previous is None or previous["completed"]:
            start = (
                previous["to"] if previous else await self.query(recorder, first_timestamp, entity)
            )
            if start is None:
                # Persist absence as a query result, never as an invented sensor sample...
                start = safe_end - WINDOW_SECONDS
            if start >= safe_end or (previous and safe_end - start < 60):
                return False
            checkpoint = {
                "import_key": str(uuid4()),
                "from": start,
                "to": min(start + WINDOW_SECONDS, safe_end),
                "sequence": 0,
                "cursor": None,
                "completed": False,
            }
        else:
            checkpoint = dict(previous)
        rows = await self.query(
            recorder, read_rows, entity, checkpoint["from"], checkpoint["to"], checkpoint["cursor"]
        )
        items = []
        size = 0
        for row in rows[:MAX_BATCH_ITEMS]:
            item = report(entity, row)
            size += len(encode(item)) + 1
            if size > MAX_BATCH_BYTES - 8192:
                if not items:
                    raise ValueError("recorder_row_exceeds_transport_limit")
                break
            items.append(item)
        completed = len(items) == len(rows)
        after = checkpoint["cursor"]
        if items:
            last = rows[len(items) - 1]
            after = {"timestamp": last["last_updated_ts"], "state_id": last["state_id"]}
        page = {
            "protocol_version": "1",
            "epoch_key": self.runtime.binding.epoch_key,
            "page_key": str(uuid4()),
            "import_key": checkpoint["import_key"],
            "entity_key": entity,
            "requested_from": timestamp(checkpoint["from"]),
            "requested_to": timestamp(checkpoint["to"]),
            "sequence": checkpoint["sequence"],
            "cursor_before": checkpoint["cursor"],
            "cursor_after": after,
            "queried_at": timestamp(time.time()),
            "coverage_note": NOTE,
            "completed": completed,
            "batch": None,
        }
        if items:
            page["batch"] = {
                "protocol_version": "1",
                "batch_key": str(uuid4()),
                "epoch_key": self.runtime.binding.epoch_key,
                "lane": "history",
                "items": items,
            }
        checkpoint.update(cursor=after, sequence=checkpoint["sequence"] + 1, completed=completed)
        await self.runtime.disk(
            self.runtime.spool.save_page, entity, previous, checkpoint, encode(page)
        )
        return True
