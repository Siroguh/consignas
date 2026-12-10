"""Bounded HTTP transport; redirects never receive the application credential."""

import json

import aiohttp

from .protocol import Batch, Binding, Delivery, InvalidReceipt, validate_delivery, validate_receipt


class TransportError(Exception):
    def __init__(self, code: str, *, blocked=False, auth=False):
        super().__init__(code)
        self.code = code
        self.blocked = blocked
        self.auth = auth


class Client:
    def __init__(self, session: aiohttp.ClientSession, url: str, token: str):
        self.session = session
        self.url = url
        self.token = token

    async def request(self, method, path, payload=None):
        try:
            async with self.session.request(
                method,
                self.url + path,
                data=payload,
                headers={
                    "Authorization": f"Bearer {self.token}",
                    "Accept": "application/json",
                    "Content-Type": "application/json",
                },
                timeout=aiohttp.ClientTimeout(total=20),
                allow_redirects=False,
            ) as response:
                if response.status in (401, 403):
                    raise TransportError("authentication_rejected", auth=True)
                if response.status != 200:
                    raise TransportError(
                        f"http_{response.status}",
                        blocked=response.status in (400, 409, 413, 415, 422),
                    )
                body = bytearray()
                async for part in response.content.iter_chunked(16_384):
                    body.extend(part)
                    if len(body) > 1_048_576:
                        raise TransportError("response_too_large")
                try:
                    return json.loads(body)
                except (ValueError, UnicodeError) as err:
                    raise TransportError("invalid_json_response") from err
        except (aiohttp.ClientError, TimeoutError) as err:
            raise TransportError("connection_failed") from err

    async def catalogue(self) -> dict:
        result = await self.request("GET", "/api/ingestion/source")
        if (
            not isinstance(result, dict)
            or result.get("protocol_version") != "1"
            or type(result.get("source_id")) is not int
            or result["source_id"] < 1
            or not isinstance(result.get("epochs"), list)
            or not result["epochs"]
            or not all(isinstance(e, str) and e.strip() for e in result["epochs"])
            or not isinstance(result.get("sensors"), list)
            or not all(
                isinstance(s, dict)
                and isinstance(s.get("entity_key"), str)
                and s.get("metric") in ("temperature", "humidity")
                for s in result["sensors"]
            )
        ):
            raise TransportError("incompatible_catalogue")
        return result

    async def send(self, binding: Binding, batch: Batch) -> dict:
        result = await self.request("POST", "/api/ingestion/batches", batch.payload)
        try:
            validate_receipt(binding, batch, result)
        except InvalidReceipt as err:
            raise TransportError("invalid_receipt") from err
        return result

    async def publish(self, binding: Binding, delivery: Delivery) -> dict:
        path = {
            "history_page": "history-pages",
            "capture_event": "capture-events",
            "live_windows": "reading-windows",
            "history_windows": "reading-windows",
        }[delivery.kind]
        result = await self.request("POST", f"/api/ingestion/{path}", delivery.payload)
        try:
            validate_delivery(binding, delivery, result)
        except InvalidReceipt as err:
            raise TransportError("invalid_receipt") from err
        return result
