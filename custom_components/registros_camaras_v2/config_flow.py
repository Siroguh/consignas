"""Pair with the application and select only enrolled physical sensors."""

from hashlib import sha256

import probatio as vol
from homeassistant.config_entries import ConfigFlow, ConfigFlowResult, OptionsFlow
from homeassistant.const import CONF_API_KEY, CONF_URL
from homeassistant.core import callback
from homeassistant.exceptions import HomeAssistantError
from homeassistant.helpers import entity_registry as er
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.selector import (
    EntitySelector,
    EntitySelectorConfig,
    SelectSelector,
    SelectSelectorConfig,
    TextSelector,
    TextSelectorConfig,
    TextSelectorType,
)

from .const import CONF_CUSTODY_URL, CONF_ENTITIES, CONF_EPOCH_KEY, CONF_SOURCE_ID, DOMAIN
from .management import CONF_OPERATOR_TOKEN, CONF_OPERATOR_URL, OperatorClient
from .protocol import normalize_url
from .transport import Client, TransportError


class CaptureConfigFlow(ConfigFlow, domain=DOMAIN):
    VERSION = 1

    @staticmethod
    @callback
    def async_get_options_flow(config_entry):
        return OperatorOptions()

    def __init__(self):
        self.pending = {}
        self.catalogue = {}
        self.existing = None

    async def async_step_user(self, user_input=None) -> ConfigFlowResult:
        return await self.connection("user", user_input)

    async def async_step_reconfigure(self, user_input=None) -> ConfigFlowResult:
        self.existing = self._get_reconfigure_entry()
        return await self.connection("reconfigure", user_input)

    async def async_step_reauth(self, entry_data) -> ConfigFlowResult:
        self.existing = self._get_reauth_entry()
        return await self.async_step_reauth_confirm()

    async def async_step_reauth_confirm(self, user_input=None) -> ConfigFlowResult:
        return await self.connection("reauth_confirm", user_input)

    async def connection(self, step, user_input):
        errors = {}
        if user_input is not None:
            try:
                url = normalize_url(
                    user_input.get(CONF_URL, self.existing.data[CONF_URL] if self.existing else "")
                )
                token = user_input.get(CONF_API_KEY, "").strip()
                if not token and self.existing:
                    token = self.existing.data[CONF_API_KEY]
                if len(token) < 32:
                    raise TransportError("authentication_rejected", auth=True)
                catalogue = await Client(async_get_clientsession(self.hass), url, token).catalogue()
                if self.existing and catalogue["source_id"] != self.existing.data[CONF_SOURCE_ID]:
                    return self.async_abort(reason="destination_bound")
                self.pending = {
                    CONF_URL: url,
                    CONF_API_KEY: token,
                    CONF_SOURCE_ID: catalogue["source_id"],
                    "sensors": catalogue["sensors"],
                }
                if self.existing:
                    # Preserve local custody when the same database moves to another address.
                    self.pending[CONF_CUSTODY_URL] = self.existing.data.get(
                        CONF_CUSTODY_URL, self.existing.data[CONF_URL]
                    )
                self.catalogue = catalogue
            except ValueError:
                errors["base"] = "invalid_address"
            except TransportError as err:
                errors["base"] = "invalid_auth" if err.auth else "cannot_connect"
            else:
                return await self.async_step_sensors()
        fields = {}
        if step != "reauth_confirm":
            fields[vol.Required(CONF_URL)] = TextSelector(
                TextSelectorConfig(type=TextSelectorType.URL)
            )
        fields[vol.Required(CONF_API_KEY) if not self.existing else vol.Optional(CONF_API_KEY)] = (
            TextSelector(TextSelectorConfig(type=TextSelectorType.PASSWORD))
        )
        schema = vol.Schema(fields)
        if self.existing:
            schema = self.add_suggested_values_to_schema(
                schema, {CONF_URL: self.existing.data[CONF_URL]}
            )
        return self.async_show_form(step_id=step, data_schema=schema, errors=errors)

    async def async_step_sensors(self, user_input=None) -> ConfigFlowResult:
        registry = er.async_get(self.hass)
        allowed = [
            s["entity_key"]
            for s in self.catalogue["sensors"]
            if s["entity_key"].startswith("sensor.")
            and (
                (registered := registry.async_get(s["entity_key"])) is None
                or registered.platform != DOMAIN
            )
        ]
        if not allowed:
            return self.async_abort(reason="no_sensors")
        epochs = self.catalogue["epochs"]
        errors = {}
        if user_input is not None:
            entities = user_input.get(CONF_ENTITIES, [])
            epoch = user_input.get(CONF_EPOCH_KEY)
            if not entities or not set(entities).issubset(allowed) or epoch not in epochs:
                errors["base"] = "invalid_selection"
            elif self.existing and epoch != self.existing.data[CONF_EPOCH_KEY]:
                return self.async_abort(reason="destination_bound")
            else:
                data = self.pending | {CONF_ENTITIES: sorted(set(entities)), CONF_EPOCH_KEY: epoch}
                identity = sha256(f"{data[CONF_URL]}|{data[CONF_SOURCE_ID]}".encode()).hexdigest()
                if self.existing:
                    return self.async_update_reload_and_abort(
                        self.existing, data=data, unique_id=identity
                    )
                await self.async_set_unique_id(identity)
                self._abort_if_unique_id_configured()
                return self.async_create_entry(title="Registros Cámaras · Captura v2", data=data)
        schema = vol.Schema(
            {
                vol.Required(
                    CONF_EPOCH_KEY,
                    default=self.existing.data[CONF_EPOCH_KEY] if self.existing else epochs[-1],
                ): SelectSelector(SelectSelectorConfig(options=epochs)),
                vol.Required(CONF_ENTITIES): EntitySelector(
                    EntitySelectorConfig(
                        domain="sensor",
                        include_entities=allowed,
                        multiple=True,
                    )
                ),
            }
        )
        if self.existing:
            schema = self.add_suggested_values_to_schema(
                schema,
                {
                    CONF_ENTITIES: self.existing.data[CONF_ENTITIES],
                },
            )
        return self.async_show_form(step_id="sensors", data_schema=schema, errors=errors)


class OperatorOptions(OptionsFlow):
    async def async_step_init(self, user_input=None):
        errors = {}
        if user_input is not None:
            token = user_input.get(CONF_OPERATOR_TOKEN, "").strip()
            if not token:
                return self.async_create_entry(title="", data=self.config_entry.options)
            try:
                result = await OperatorClient(
                    async_get_clientsession(self.hass), self.config_entry.data[CONF_URL], token
                ).request("GET", "/chambers", query={"per_page": 1})
                if not result["ok"] or not isinstance(result["result"].get("data"), list):
                    errors["base"] = "invalid_auth"
                else:
                    return self.async_create_entry(
                        title="",
                        data={
                            CONF_OPERATOR_TOKEN: token,
                            CONF_OPERATOR_URL: self.config_entry.data[CONF_URL],
                        },
                    )
            except HomeAssistantError:
                errors["base"] = "cannot_connect"
        return self.async_show_form(
            step_id="init",
            data_schema=vol.Schema(
                {
                    vol.Optional(CONF_OPERATOR_TOKEN): TextSelector(
                        TextSelectorConfig(type=TextSelectorType.PASSWORD)
                    )
                }
            ),
            errors=errors,
        )
