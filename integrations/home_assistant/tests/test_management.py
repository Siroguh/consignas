from unittest.mock import AsyncMock, patch

import aiohttp
import pytest
from aiohttp import web
from homeassistant.core import Context
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError, Unauthorized

from custom_components.registros_camaras_v2.const import DOMAIN
from custom_components.registros_camaras_v2.management import (
    CONF_OPERATOR_TOKEN,
    CONF_OPERATOR_URL,
    OperatorClient,
    register,
)

from .conftest import BINDING


async def test_operator_services_require_admin_and_a_separate_destination_bound_key(
    hass, entry, hass_read_only_user
):
    register(hass)
    data = {"config_entry_id": entry.entry_id, "path": "/operations"}
    with pytest.raises(Unauthorized):
        await hass.services.async_call(
            DOMAIN,
            "request",
            data,
            blocking=True,
            return_response=True,
            context=Context(user_id=hass_read_only_user.id),
        )
    with pytest.raises(ServiceValidationError, match="clave de operador"):
        await hass.services.async_call(DOMAIN, "request", data, blocking=True, return_response=True)
    hass.config_entries.async_update_entry(
        entry, options={CONF_OPERATOR_TOKEN: "operator-secret", CONF_OPERATOR_URL: BINDING.url}
    )
    with patch.object(
        OperatorClient, "request", new=AsyncMock(return_value={"ok": True})
    ) as request:
        result = await hass.services.async_call(
            DOMAIN, "request", data, blocking=True, return_response=True
        )
        assert result == {"ok": True}
        request.assert_awaited_once_with("GET", "/operations", None, None)
    hass.config_entries.async_update_entry(
        entry, data={**entry.data, "url": "https://different.test"}
    )
    with pytest.raises(ServiceValidationError, match="destino|clave de operador"):
        await hass.services.async_call(DOMAIN, "request", data, blocking=True, return_response=True)


async def test_operator_transport_preserves_command_and_rejection_without_redirects(
    aiohttp_server, socket_enabled
):
    payload = {"command_id": "b6f52620-7170-4b2a-a903-92d337267081", "quantity": "12"}
    received = []

    async def accept(request):
        assert request.headers["Authorization"] == "Bearer operator-secret"
        received.append(await request.json())
        return web.json_response({"errors": {"quantity": ["No válida"]}}, status=422)

    async def redirect(_):
        return web.Response(status=302, headers={"Location": "/not-allowed"})

    app = web.Application()
    app.router.add_post("/api/home-assistant/workspace/lots", accept)
    app.router.add_get("/api/home-assistant/operations", redirect)
    server = await aiohttp_server(app)
    async with aiohttp.ClientSession() as session:
        client = OperatorClient(session, str(server.make_url("/")).rstrip("/"), "operator-secret")
        result = await client.request("POST", "/workspace/lots", payload)
        assert result["status"] == 422 and not result["ok"]
        assert received == [payload]
        with pytest.raises(HomeAssistantError):
            await client.request("GET", "/operations")
        for path in (
            "https://outside.test/operations",
            "/workspace/../account",
            "/workspace//lots",
        ):
            with pytest.raises(ServiceValidationError):
                await client.request("GET", path)
        with pytest.raises(ServiceValidationError, match="UUID"):
            await client.request("POST", "/workspace/lots", {"quantity": "1"})


async def test_operator_options_validate_permissions_without_changing_capture(hass, entry):
    original = dict(entry.data)
    with patch.object(
        OperatorClient,
        "request",
        new=AsyncMock(return_value={"ok": True, "result": {"protocol_version": 1}}),
    ):
        result = await hass.config_entries.options.async_init(
            entry.entry_id, data={CONF_OPERATOR_TOKEN: "operator-secret"}
        )
    assert result["type"] == "create_entry"
    assert entry.options[CONF_OPERATOR_URL] == BINDING.url
    assert entry.options[CONF_OPERATOR_TOKEN] == "operator-secret"
    assert entry.data == original


async def test_package_contains_cards_and_native_actions():
    import importlib.util
    from pathlib import Path
    from zipfile import ZipFile

    path = Path(__file__).parents[1] / "package.py"
    spec = importlib.util.spec_from_file_location("package", path)
    package = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(package)
    with ZipFile(package.build()) as archive:
        assert (
            "custom_components/registros_camaras_v2/frontend/consignas-cards.js"
            in archive.namelist()
        )
        assert "custom_components/registros_camaras_v2/services.yaml" in archive.namelist()


async def test_cards_are_served_by_the_normal_integration(hass, hass_client):
    from homeassistant.setup import async_setup_component

    from custom_components.registros_camaras_v2.frontend import setup

    assert await async_setup_component(hass, "http", {})
    await setup(hass)
    client = await hass_client()
    response = await client.get("/consignas/consignas-cards.js")
    assert response.status == 200
    javascript = await response.text()
    assert "consignas-camera-card" in javascript
    assert "registros_camaras_v2" in javascript


async def test_chamber_entities_preserve_missing_state_and_decimal_piece_counts(hass, entry):
    from custom_components.registros_camaras_v2.chambers import Chambers, ChamberState

    coordinator = Chambers(hass, entry)
    coordinator.async_set_updated_data(
        {
            7: {
                "chamber": {"name": "407", "code": "407"},
                "revision": 4,
                "state": {"mode": "automatic", "participants": [{"quantity": "747.000"}]},
            }
        }
    )
    entity = ChamberState(coordinator, entry, 7)
    assert entity.available
    assert entity.extra_state_attributes["quantity"] == 747
    coordinator.async_set_updated_data(
        {7: {"chamber": {"name": "407", "code": "407"}, "state": None}}
    )
    assert not entity.available
    assert entity.extra_state_attributes["active_lots"] is None


async def test_location_entities_include_storage_and_keep_failed_snapshots_unavailable(hass, entry):
    from custom_components.registros_camaras_v2.chambers import Chambers

    hass.config_entries.async_update_entry(
        entry, options={CONF_OPERATOR_TOKEN: "operator-secret", CONF_OPERATOR_URL: BINDING.url}
    )

    async def request(method, path, **kwargs):
        if path == "/workspace/chambers":
            return {
                "ok": True,
                "result": {
                    "data": {
                        "data": [
                            {"id": 9, "kind": "storage", "name": "108"},
                            {"id": 29, "kind": "chamber", "name": "407"},
                            {"id": 38, "kind": "terminal", "name": "Finalizado"},
                        ]
                    }
                },
            }
        if path == "/workspace/chambers/9/setpoint":
            return {
                "ok": True,
                "result": {"data": {"state": {"mode": "empty", "participants": []}}},
            }
        if path == "/workspace/chambers/29/setpoint":
            return {"ok": False, "status": 503}
        raise AssertionError(path)

    with patch.object(OperatorClient, "request", side_effect=request):
        data = await Chambers(hass, entry)._async_update_data()
    assert set(data) == {9, 29}
    assert data[9]["state"]["participants"] == []
    assert data[29]["state"] is None
