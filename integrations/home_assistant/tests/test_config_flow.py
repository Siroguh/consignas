from copy import deepcopy
from unittest.mock import AsyncMock, patch

from homeassistant.data_entry_flow import FlowResultType

from custom_components.registros_camaras_v2.const import DOMAIN
from custom_components.registros_camaras_v2.transport import TransportError

from .conftest import BINDING, CATALOGUE, TOKEN


async def test_pairing_uses_server_source_and_selected_sensors(hass):
    with (
        patch(
            "custom_components.registros_camaras_v2.transport.Client.catalogue",
            new=AsyncMock(return_value=CATALOGUE),
        ),
        patch("custom_components.registros_camaras_v2.async_setup_entry", return_value=True),
    ):
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={"source": "user"},
            data={
                "url": BINDING.url + "/",
                "api_key": TOKEN,
            },
        )
        assert result["step_id"] == "sensors"
        result = await hass.config_entries.flow.async_configure(
            result["flow_id"],
            {
                "epoch_key": "epoch-1",
                "entities": ["sensor.temperature"],
            },
        )
        assert result["type"] is FlowResultType.CREATE_ENTRY
        assert result["data"]["source_id"] == 42
        assert result["data"]["url"] == BINDING.url
        assert result["data"]["entities"] == ["sensor.temperature"]
        await hass.async_block_till_done()


async def test_invalid_key_leaves_configuration_open(hass):
    with patch(
        "custom_components.registros_camaras_v2.transport.Client.catalogue",
        new=AsyncMock(side_effect=TransportError("authentication_rejected", auth=True)),
    ):
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={"source": "user"},
            data={
                "url": BINDING.url,
                "api_key": TOKEN,
            },
        )
        assert result["type"] is FlowResultType.FORM
        assert result["errors"] == {"base": "invalid_auth"}


async def test_reconfiguration_cannot_move_pending_data_to_another_source(hass, entry):
    other = deepcopy(CATALOGUE)
    other["source_id"] = 999
    with patch(
        "custom_components.registros_camaras_v2.transport.Client.catalogue",
        new=AsyncMock(return_value=other),
    ):
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={
                "source": "reconfigure",
                "entry_id": entry.entry_id,
            },
            data={"url": "https://different.example.test", "api_key": TOKEN},
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "destination_bound"


async def test_reconfiguration_moves_the_connection_but_preserves_original_custody(hass, entry):
    with (
        patch(
            "custom_components.registros_camaras_v2.transport.Client.catalogue",
            new=AsyncMock(return_value=CATALOGUE),
        ),
        patch("custom_components.registros_camaras_v2.async_setup_entry", return_value=True),
    ):
        for url in ("https://consignas.example.test", "https://moved.example.test"):
            result = await hass.config_entries.flow.async_init(
                DOMAIN,
                context={"source": "reconfigure", "entry_id": entry.entry_id},
                data={"url": url},
            )
            assert result["step_id"] == "sensors"
            result = await hass.config_entries.flow.async_configure(
                result["flow_id"],
                {"epoch_key": "epoch-1", "entities": ["sensor.temperature"]},
            )
            assert result["type"] is FlowResultType.ABORT
            assert result["reason"] == "reconfigure_successful"
            await hass.async_block_till_done()
            assert entry.data["url"] == url
            assert entry.data["custody_url"] == BINDING.url
            assert entry.data["api_key"] == TOKEN


async def test_source_cannot_change_when_renewing_a_token(hass, entry):
    other = deepcopy(CATALOGUE)
    other["source_id"] = 999
    with patch(
        "custom_components.registros_camaras_v2.transport.Client.catalogue",
        new=AsyncMock(return_value=other),
    ):
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={
                "source": "reconfigure",
                "entry_id": entry.entry_id,
            },
            data={"url": BINDING.url, "api_key": TOKEN},
        )
        assert result["reason"] == "destination_bound"


async def test_old_integration_outputs_cannot_be_capture_inputs(hass, entity_registry):
    entity_registry.async_get_or_create(
        "sensor", "registros_camaras", "setpoint", suggested_object_id="temperature"
    )
    with patch(
        "custom_components.registros_camaras_v2.transport.Client.catalogue",
        new=AsyncMock(return_value=CATALOGUE),
    ):
        result = await hass.config_entries.flow.async_init(
            DOMAIN,
            context={"source": "user"},
            data={
                "url": BINDING.url,
                "api_key": TOKEN,
            },
        )
        assert result["type"] is FlowResultType.ABORT
        assert result["reason"] == "no_sensors"
