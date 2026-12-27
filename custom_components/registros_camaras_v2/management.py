"""Native HA actions for the application's authenticated operator interface."""

import json
import re
import time
from datetime import datetime
from urllib.parse import urlencode
from uuid import UUID

import aiohttp
import probatio as vol
from homeassistant.const import CONF_URL
from homeassistant.core import SupportsResponse
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError, Unauthorized
from homeassistant.helpers.aiohttp_client import async_get_clientsession

from .const import CONF_ENTITIES, DOMAIN
from .recovery import SETTLE_SECONDS
from .windows import SECONDS

CONF_OPERATOR_TOKEN = "operator_token"
CONF_OPERATOR_URL = "operator_url"
PATH = re.compile(
    r"/(?:chambers|occupancy|lots|lot-portions|lot-registrations|incidents|"
    r"movements|sensors|plans|sources|alerts|alert-conditions)(?:/[a-z0-9-]+)*\Z"
)


class OperatorClient:
    def __init__(self, session, url, token):
        self.session = session
        self.url = url
        self.token = token

    async def request(self, method, path, data=None, query=None):
        if not PATH.fullmatch(path) or "//" in path:
            raise ServiceValidationError("Ruta de Consignas no válida.")
        if method not in ("GET", "POST", "PATCH", "DELETE"):
            raise ServiceValidationError("Método no válido.")
        if method != "GET":
            if not isinstance(data, dict):
                raise ServiceValidationError("Operación no válida.")
            try:
                UUID(str(data.get("command_id")))
            except ValueError as err:
                raise ServiceValidationError("La operación necesita un command_id UUID.") from err
        query = query or {}
        if any(not isinstance(k, str) or type(v) not in (str, int, bool) for k, v in query.items()):
            raise ServiceValidationError("Filtros no válidos.")
        suffix = (
            "?"
            + urlencode({k: str(v).lower() if isinstance(v, bool) else v for k, v in query.items()})
            if query
            else ""
        )
        payload = json.dumps(data, ensure_ascii=False).encode() if data is not None else None
        if payload and len(payload) > 1_048_576:
            raise ServiceValidationError("El formulario es demasiado grande.")
        try:
            async with self.session.request(
                method,
                self.url + "/api" + path + suffix,
                data=payload,
                headers={
                    "Authorization": f"Bearer {self.token}",
                    "Accept": "application/json",
                    "Content-Type": "application/json",
                },
                allow_redirects=False,
                timeout=aiohttp.ClientTimeout(total=30),
            ) as response:
                body = bytearray()
                async for part in response.content.iter_chunked(16_384):
                    body.extend(part)
                    if len(body) > 4_194_304:
                        raise HomeAssistantError(
                            "Respuesta demasiado grande; conserva el borrador."
                        )
                try:
                    result = json.loads(body)
                except (ValueError, UnicodeError) as err:
                    raise HomeAssistantError(
                        "Respuesta no verificable; conserva el borrador."
                    ) from err
                if response.status >= 500 or 300 <= response.status < 400:
                    raise HomeAssistantError(
                        "Respuesta incierta del servidor; reintenta el mismo borrador."
                    )
                return {
                    "ok": 200 <= response.status < 300,
                    "status": response.status,
                    "result": result,
                }
        except (aiohttp.ClientError, TimeoutError) as err:
            raise HomeAssistantError(
                "Sin confirmación del servidor; reintenta el mismo borrador."
            ) from err


def register(hass):
    async def require_user(call):
        user_id = call.context.user_id
        user = await hass.auth.async_get_user(user_id) if user_id else None
        if user is None or not user.is_active:
            raise Unauthorized(context=call.context)

    async def recover(call):
        await require_user(call)
        entry = hass.config_entries.async_get_entry(call.data["config_entry_id"])
        if entry is None or entry.domain != DOMAIN or not getattr(entry, "runtime_data", None):
            raise ServiceValidationError("Selecciona una conexión activa de Consignas.")
        runtime = entry.runtime_data
        if call.data["statistics"]:
            runtime.statistics.requested.set()
            return
        entity = call.data.get("entity_id")
        if entity not in entry.data[CONF_ENTITIES]:
            raise ServiceValidationError("Selecciona un sensor de esta conexión.")
        try:
            a, b = (datetime.fromisoformat(call.data[k]) for k in ("from", "to"))
            if not a.tzinfo or not b.tzinfo or a.timestamp() % SECONDS or b.timestamp() % SECONDS:
                raise ValueError
            start, end = int(a.timestamp()), int(b.timestamp())
            if not start < end <= time.time() - SETTLE_SECONDS or end - start > 31 * 86400:
                raise ValueError
        except (KeyError, ValueError) as err:
            raise ServiceValidationError(
                "Usa fechas ISO con zona, múltiplos de cinco minutos y hasta 31 días cerrados."
            ) from err
        await runtime.disk(runtime.windows.request_period, entity, start, end)

    hass.services.async_register(
        DOMAIN,
        "recover",
        recover,
        schema=vol.Schema(
            {
                vol.Required("config_entry_id"): str,
                vol.Optional("entity_id"): str,
                vol.Optional("from"): str,
                vol.Optional("to"): str,
                vol.Optional("statistics", default=False): bool,
            }
        ),
    )

    async def request(call):
        await require_user(call)
        entry = hass.config_entries.async_get_entry(call.data["config_entry_id"])
        if entry is None or entry.domain != DOMAIN:
            raise ServiceValidationError(
                "Selecciona la conexión de Consignas en el editor de la tarjeta."
            )
        token = entry.options.get(CONF_OPERATOR_TOKEN)
        if not token or entry.options.get(CONF_OPERATOR_URL) != entry.data[CONF_URL]:
            raise ServiceValidationError(
                "Configura la clave de operador en los ajustes de la integración Consignas."
            )
        return await OperatorClient(
            async_get_clientsession(hass), entry.data[CONF_URL], token
        ).request(
            call.data["method"], call.data["path"], call.data.get("data"), call.data.get("query")
        )

    hass.services.async_register(
        DOMAIN,
        "request",
        request,
        schema=vol.Schema(
            {
                vol.Required("config_entry_id"): str,
                vol.Required("path"): str,
                vol.Optional("method", default="GET"): vol.In(["GET", "POST", "PATCH", "DELETE"]),
                vol.Optional("data"): dict,
                vol.Optional("query"): dict,
            }
        ),
        supports_response=SupportsResponse.ONLY,
    )
