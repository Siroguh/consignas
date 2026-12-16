"""Bounded Recorder queries and atomic, restartable page custody."""

import json
import time
from datetime import UTC, datetime
from urllib.parse import urlencode

from homeassistant.helpers.recorder import get_instance, session_scope

from .const import CONF_ENTITIES

SETTLE_SECONDS = 120


def timestamp(seconds):
    return datetime.fromtimestamp(seconds, UTC).isoformat()


def read_rows(hass, entity, start, end, cursor):
    from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
    from sqlalchemy import and_, or_, select

    query = (
        select(
            States.state_id,
            States.state,
            States.last_updated_ts,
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
    query = query.order_by(States.last_updated_ts, States.state_id).limit(101)
    with session_scope(hass=hass, read_only=True) as session:
        return [dict(row._mapping) for row in session.execute(query)]


def report(entity, row):
    raw_attributes = row["shared_attrs"]
    attributes = json.loads(raw_attributes) if raw_attributes else {}
    if not isinstance(attributes, dict):
        raise ValueError("recorder_attributes_not_an_object")
    return {
        "entity_key": entity,
        "state": row["state"] if row["state"] is not None else "",
        "unit": attributes.get("unit_of_measurement"),
        "timestamp": timestamp(row["last_updated_ts"]),
    }


class WindowRecovery:
    def __init__(self, runtime):
        self.runtime = runtime
        self.hass = runtime.hass
        self.expired = []

    async def review(self):
        from .windows import SECONDS

        runtime = self.runtime
        store = runtime.windows
        end = int((time.time() - SETTLE_SECONDS) // SECONDS) * SECONDS
        floor = end - get_instance(self.hass).keep_days * 86400
        periods = await runtime.disk(store.review_periods, end, floor)
        expired = []
        for start, stop in periods:
            query = urlencode({"from": timestamp(start), "to": timestamp(stop)})
            report = await runtime.client.request("GET", f"/api/ingestion/quality?{query}")
            if report["source_id"] != runtime.binding.source_id:
                raise ValueError("quality_destination_changed")
            requests = []
            for gap in report["data"]:
                entity = gap["entity_key"]
                if entity not in runtime.entry.data[CONF_ENTITIES] or not gap["needs_recovery"]:
                    continue
                a = int(datetime.fromisoformat(gap["from"]).timestamp())
                b = int(datetime.fromisoformat(gap["to"]).timestamp())
                if not start <= a < b <= stop or a % SECONDS or b % SECONDS:
                    raise ValueError("invalid_quality_period")
                if a < floor:
                    expired.append((entity, a, min(b, floor)))
                if b > floor:
                    requests.append((entity, max(a, floor), b))
            await runtime.disk(store.reviewed, start, end, requests)
        await runtime.disk(store.finish_review, end)
        if expired:
            self.expired = expired[-100:]

    async def query(self, recorder, function, *args):
        from sqlalchemy.exc import SQLAlchemyError

        try:
            return await recorder.async_add_executor_job(function, self.hass, *args)
        except SQLAlchemyError as err:
            raise RuntimeError("recorder_query_failed") from err

    async def once(self, entity):
        store = self.runtime.windows
        page = await self.runtime.disk(store.recovery_page, entity, time.time())
        if page is None:
            return None
        previous, checkpoint = page
        try:
            return await self.read_page(entity, previous, checkpoint)
        except (KeyError, RuntimeError, ValueError, TypeError, OverflowError) as err:
            await self.runtime.disk(
                store.recorder_failure,
                entity,
                type(err).__name__,
                checkpoint.get("from"),
                checkpoint.get("to"),
                time.time(),
            )
            raise

    async def read_page(self, entity, previous, checkpoint):
        from .windows import SECONDS

        recorder = get_instance(self.hass)
        if not recorder.recording or (
            recorder.entity_filter and not recorder.entity_filter(entity)
        ):
            raise ValueError("recorder_disabled_or_entity_excluded")
        store = self.runtime.windows
        safe_end = int((time.time() - SETTLE_SECONDS) // SECONDS) * SECONDS
        if checkpoint["to"] > safe_end:
            return False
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
