"""Native HA actions for the application's authenticated operator interface."""

import json
import re
from urllib.parse import urlencode
from uuid import UUID

import aiohttp
import probatio as vol
from homeassistant.const import CONF_URL
from homeassistant.core import SupportsResponse
from homeassistant.exceptions import HomeAssistantError, ServiceValidationError
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.service import async_register_admin_service

from .const import DOMAIN

CONF_OPERATOR_TOKEN = "operator_token"
CONF_OPERATOR_URL = "operator_url"
PATH = re.compile(r"/(?:operations|forms/[a-z0-9-]+|workspace/[a-zA-Z0-9/-]+)\Z")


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
            if not path.startswith("/workspace/") or not isinstance(data, dict):
                raise ServiceValidationError("Operación no válida.")
            try:
                UUID(str(data.get("command_id") or data.get("_command_id")))
            except ValueError as err:
                raise ServiceValidationError("La operación necesita un command_id UUID.") from err
        query = query or {}
        if any(not isinstance(k, str) or type(v) not in (str, int, bool) for k, v in query.items()):
            raise ServiceValidationError("Filtros no válidos.")
        suffix = "?" + urlencode(query) if query else ""
        payload = json.dumps(data, ensure_ascii=False).encode() if data is not None else None
        if payload and len(payload) > 1_048_576:
            raise ServiceValidationError("El formulario es demasiado grande.")
        try:
            async with self.session.request(
                method,
                self.url + "/api/home-assistant" + path + suffix,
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
    async def request(call):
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

    async_register_admin_service(
        hass,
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
