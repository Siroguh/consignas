from hashlib import sha256
from pathlib import Path
from unittest.mock import AsyncMock, patch

import pytest
from pytest_homeassistant_custom_component.common import MockConfigEntry

from custom_components.registros_camaras_v2.const import DOMAIN
from custom_components.registros_camaras_v2.protocol import Binding, encode
from custom_components.registros_camaras_v2.runtime import Runtime
from custom_components.registros_camaras_v2.spool import Spool

pytest_plugins = "pytest_homeassistant_custom_component"
TOKEN = "test-application-token-longer-than-thirty-two-characters"
BINDING = Binding("https://app.example.test", 42, "epoch-1")
CATALOGUE = {
    "protocol_version": "1",
    "source_id": 42,
    "epochs": ["epoch-1"],
    "sensors": [{"entity_key": "sensor.temperature", "metric": "temperature", "name": "T"}],
}


def report(key="a", state="5"):
    return key, encode(
        {
            "entity_key": "sensor.temperature",
            "namespace": "ha-report-v1",
            "event_key": key,
            "state": state,
            "unit": "°C",
            "timestamp": "2026-12-08T10:00:00.123456Z",
            "attributes": {"name": " T "},
        }
    )


def receipt(batch, disposition="new"):
    return {
        "protocol_version": "1",
        "source_id": 42,
        "epoch_key": "epoch-1",
        "batch_key": batch.key,
        "batch_id": 123,
        "lane": batch.lane,
        "payload_sha256": sha256(batch.payload).hexdigest(),
        "custody": True,
        "item_count": batch.count,
        "items": [
            {
                "ordinal": i,
                "disposition": disposition,
                "reading_id": i + 1,
                "variant_id": i + 1,
                **({"error": "unknown_sensor"} if disposition == "quarantined" else {}),
            }
            for i in range(batch.count)
        ],
    }


@pytest.fixture(autouse=True)
def custom_integrations(enable_custom_integrations):
    yield


@pytest.fixture
def spool(tmp_path):
    store = Spool(tmp_path / "spool.sqlite3", BINDING)
    store.open()
    return store


@pytest.fixture
def entry(hass):
    entry = MockConfigEntry(
        domain=DOMAIN,
        title="Capture",
        data={
            "url": BINDING.url,
            "api_key": TOKEN,
            "source_id": BINDING.source_id,
            "epoch_key": BINDING.epoch_key,
            "entities": ["sensor.temperature"],
        },
    )
    entry.add_to_hass(hass)
    return entry


@pytest.fixture
async def runtime(hass, entry, tmp_path):
    runtime = Runtime(hass, entry)
    runtime.spool = Spool(Path(tmp_path) / "runtime.sqlite3", BINDING)
    with (
        patch.object(runtime, "_start_tasks"),
        patch.object(runtime.client, "send", new=AsyncMock()),
    ):
        await runtime.start()
        yield runtime
        await runtime.stop()
