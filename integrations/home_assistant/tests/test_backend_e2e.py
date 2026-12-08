"""Opt-in full circuit against an isolated PostgreSQL database and the compiled API."""

import asyncio
import json
import os
import re
import secrets
import socket
import subprocess
import time
import urllib.request
from datetime import UTC, datetime, timedelta
from hashlib import sha256
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit
from uuid import uuid4
from zoneinfo import ZoneInfo

import aiohttp
import pytest
from homeassistant.components.recorder.db_schema import StateAttributes, States, StatesMeta
from homeassistant.helpers.recorder import session_scope

from custom_components.registros_camaras_v2.protocol import Binding
from custom_components.registros_camaras_v2.spool import Spool
from custom_components.registros_camaras_v2.transport import Client

pytestmark = pytest.mark.skipif(
    os.getenv("RUN_BACKEND_E2E") != "1",
    reason="Set RUN_BACKEND_E2E=1 with the local PostgreSQL container and compiled backend",
)
ROOT = Path(__file__).resolve().parents[3]


@pytest.fixture
def mock_recorder_before_hass(recorder_db_url):
    yield


class Backend:
    def __init__(self, database, env, port):
        self.database, self.env = database, env
        self.url = f"http://127.0.0.1:{port}"

    def command(self, *args):
        return subprocess.check_output(
            [str(ROOT / "target/debug/registros_camaras2"), *args],
            cwd=ROOT,
            env=self.env,
            text=True,
            stderr=subprocess.STDOUT,
        )

    def sql(self, sql):
        return subprocess.check_output(
            [
                "docker",
                "compose",
                "exec",
                "-T",
                "database",
                "psql",
                "-U",
                "registros_camaras2",
                "-d",
                self.database,
                "-At",
                "-c",
                sql,
            ],
            cwd=ROOT,
            text=True,
        ).strip()


@pytest.fixture
def backend(tmp_path, socket_enabled):
    database = "capture_e2e_" + uuid4().hex
    env = dict(os.environ)
    for line in (ROOT / ".env").read_text().splitlines():
        if line.startswith("DATABASE_URL="):
            parts = urlsplit(line.split("=", 1)[1].strip().strip('"').strip("'"))
            env["DATABASE_URL"] = urlunsplit(parts._replace(path="/" + database))
    assert "DATABASE_URL" in env
    ingest_token = secrets.token_urlsafe(40)
    env.update(HA_INGEST_TOKEN_SHA256=sha256(ingest_token.encode()).hexdigest())
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    admin = Backend("registros_camaras2", env, port)
    admin.sql(f'CREATE DATABASE "{database}"')
    app = Backend(database, env, port)
    process = None
    try:
        app.command("migrate")
        source = tmp_path / "source.json"
        source.write_text(
            json.dumps(
                {
                    "installation_key": str(uuid4()),
                    "name": "Isolated E2E",
                    "epoch_key": "e2e",
                    "sensors": [
                        {"entity_key": f"sensor.{metric}", "metric": metric, "name": metric}
                        for metric in ("temperature", "humidity")
                    ],
                }
            )
        )
        app.source = int(
            re.search(r"HA_INGEST_SOURCE_ID=(\d+)", app.command("ingestion:enroll", str(source)))[1]
        )
        env["HA_INGEST_SOURCE_ID"] = str(app.source)
        actor = app.sql(
            "INSERT INTO actors(kind,label) VALUES ('person','Isolated E2E') RETURNING id"
        ).splitlines()[0]
        app.token = app.command(
            "api:token", actor, "E2E", "--write", "--plans", "--production"
        ).splitlines()[-1]
        app.ingest_token = ingest_token
        with (tmp_path / "api.log").open("w") as log:
            process = subprocess.Popen(
                [
                    str(ROOT / "target/debug/registros_camaras2"),
                    "serve",
                    "--host",
                    "127.0.0.1",
                    "--port",
                    str(port),
                ],
                cwd=ROOT,
                env=env,
                stdout=log,
                stderr=log,
            )
            for _ in range(100):
                try:
                    with urllib.request.urlopen(app.url + "/up", timeout=1):
                        break
                except OSError:
                    if process.poll() is not None:
                        raise RuntimeError("E2E API exited; inspect api.log") from None
                    time.sleep(0.05)
            else:
                raise RuntimeError("E2E API did not become ready")
            yield app
    finally:
        if process:
            process.terminate()
            process.wait(timeout=10)
        admin.sql(f'DROP DATABASE "{database}" WITH (FORCE)')


async def test_recorder_to_postgres_retracts_missing_data_incidents_and_replays_lost_acks(
    backend, recorder_mock, hass, runtime, tmp_path
):
    now = datetime.now(UTC)
    day = now.astimezone(ZoneInfo("Europe/Madrid")).date() - timedelta(days=1)
    start = datetime.combine(day, datetime.min.time(), ZoneInfo("Europe/Madrid")).astimezone(UTC)
    runtime.binding = Binding("https://e2e.invalid", backend.source, "e2e")
    runtime.spool = Spool(tmp_path / "e2e.sqlite3", runtime.binding)
    await runtime.disk(runtime.spool.open)
    async with aiohttp.ClientSession() as session:

        async def api(method, path, body=None):
            async with session.request(
                method,
                backend.url + "/api" + path,
                json=body,
                headers={"Authorization": "Bearer " + backend.token},
            ) as response:
                result = await response.json()
                assert response.status == 200, result
                return result

        def revision(**fields):
            return {
                "command_id": str(uuid4()),
                "expected_revision": 0,
                "reason": "Isolated E2E",
                **fields,
            }

        chambers = await api("GET", "/chambers?per_page=100")
        chamber = next(c["id"] for c in chambers["data"] if c["code"] == "villarroya-01-01-102")
        sensors = (await api("GET", "/sensors"))["data"]
        for sensor in sensors:
            await api(
                "POST",
                f"/sensors/{sensor['id']}/mappings",
                revision(
                    intervals=[
                        {
                            "chamber_id": chamber,
                            "starts_at": start.isoformat(),
                            "ends_at": None,
                            "position": 1,
                            "certainty": "confirmed",
                            "evidence_note": "E2E",
                        }
                    ]
                ),
            )
        plan = await api(
            "POST",
            "/plans",
            {"command_id": str(uuid4()), "code": "E2E", "name": "E2E", "reason": "E2E"},
        )
        version = await api(
            "POST",
            f"/plans/{plan['id']}/versions",
            revision(
                title="E2E",
                steps=[
                    {
                        "name": "Final",
                        "duration_days": None,
                        "temperature_min": "4",
                        "temperature_max": "8",
                        "humidity_min": "60",
                        "humidity_max": "80",
                    }
                ],
            ),
        )
        await api(
            "POST",
            f"/chambers/{chamber}/plan-revisions",
            revision(
                intervals=[
                    {
                        "plan_version_id": version["id"],
                        "starts_on": day.isoformat(),
                        "ends_on": None,
                    }
                ]
            ),
        )
        lot = await api(
            "POST",
            "/lots",
            {
                "command_id": str(uuid4()),
                "code": "E2E",
                "created_on": day.isoformat(),
                "unit": "pieces",
                "quantity": "10",
                "chamber_id": chamber,
                "occurred_on": day.isoformat(),
                "reason": "E2E",
            },
        )
        await asyncio.to_thread(backend.command, "deviations:process", "--limit", "100")
        original = (await api("GET", f"/lots/{lot['lot_id']}/incidents"))["data"]
        assert len(original) == 2
        assert all(i["fact_status"] == "active" for i in original)

        def seed():
            with session_scope(hass=hass) as db:
                for metric, value, unit in [("temperature", "6", "°C"), ("humidity", "70", "%")]:
                    meta = StatesMeta(entity_id=f"sensor.{metric}")
                    attrs = StateAttributes(shared_attrs=json.dumps({"unit_of_measurement": unit}))
                    db.add_all([meta, attrs])
                    db.flush()
                    at = start
                    while at < now - timedelta(minutes=2):
                        db.add(
                            States(
                                metadata_id=meta.metadata_id,
                                attributes_id=attrs.attributes_id,
                                state=value,
                                last_updated_ts=at.timestamp(),
                            )
                        )
                        at += timedelta(hours=1)

        await recorder_mock.async_add_executor_job(seed)
        client = Client(session, backend.url, backend.ingest_token)
        for metric in ("temperature", "humidity"):
            while await runtime.recovery.once(f"sensor.{metric}"):
                pass
        batches = 0
        while delivery := await runtime.disk(
            runtime.spool.next_delivery, "history_page", time.time()
        ):
            first = await client.publish(runtime.binding, delivery)
            second = await client.publish(runtime.binding, delivery)
            assert first == second
            await runtime.disk(runtime.spool.acknowledge_delivery, delivery, second)
            batches += first["batch"] is not None
        await asyncio.to_thread(backend.command, "ingestion:process", "--limit", "100")
        await asyncio.to_thread(backend.command, "deviations:process", "--limit", "100")
        revised = (await api("GET", f"/lots/{lot['lot_id']}/incidents"))["data"]
        assert {i["id"] for i in revised} == {i["id"] for i in original}
        assert all(i["fact_status"] == "superseded" for i in revised)
        assert (
            int(await asyncio.to_thread(backend.sql, "SELECT count(*) FROM ingestion_batches"))
            == batches
        )
        assert (
            int(await asyncio.to_thread(backend.sql, "SELECT count(*) FROM incident_revisions"))
            == 4
        )
        delivery = await runtime.disk(runtime.spool.next_delivery, "capture_event", time.time())
        receipt = await client.publish(runtime.binding, delivery)
        await runtime.disk(runtime.spool.acknowledge_delivery, delivery, receipt)
        assert int(await asyncio.to_thread(backend.sql, "SELECT count(*) FROM capture_events")) == 1
