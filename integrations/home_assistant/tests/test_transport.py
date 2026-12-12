import aiohttp
import pytest
from aiohttp import web

from custom_components.registros_camaras_v2.protocol import Delivery, encode
from custom_components.registros_camaras_v2.transport import Client, TransportError

from .conftest import BINDING, TOKEN
from .test_windows import receipt


async def test_real_http_sends_exact_bytes_and_requires_matching_ack(
    aiohttp_server, socket_enabled
):
    delivery = Delivery(
        "key",
        "live_windows",
        encode({"lane": "live", "generated_at": "2026-12-10T00:00:00Z", "windows": []}),
    )

    async def accept(request):
        assert request.headers["Authorization"] == f"Bearer {TOKEN}"
        assert await request.read() == delivery.payload
        return web.json_response(receipt(delivery))

    app = web.Application()
    app.router.add_post("/api/ingestion/reading-windows", accept)
    server = await aiohttp_server(app)
    async with aiohttp.ClientSession() as session:
        client = Client(session, str(server.make_url("/")).rstrip("/"), TOKEN)
        assert await client.publish(BINDING, delivery) == receipt(delivery)


async def test_redirect_is_not_followed(aiohttp_server, socket_enabled):
    redirected = False

    async def redirect(_request):
        return web.Response(status=302, headers={"Location": "/other"})

    async def other(_request):
        nonlocal redirected
        redirected = True
        return web.json_response({})

    app = web.Application()
    app.router.add_get("/api/ingestion/source", redirect)
    app.router.add_get("/other", other)
    server = await aiohttp_server(app)
    async with aiohttp.ClientSession() as session:
        client = Client(session, str(server.make_url("/")).rstrip("/"), TOKEN)
        with pytest.raises(TransportError, match="http_302"):
            await client.catalogue()
    assert not redirected


async def test_success_status_without_receipt_is_not_custody(aiohttp_server, socket_enabled):
    async def wrong(_request):
        return web.json_response({"ok": True})

    app = web.Application()
    app.router.add_post("/api/ingestion/reading-windows", wrong)
    server = await aiohttp_server(app)
    delivery = Delivery(
        "key",
        "live_windows",
        encode({"lane": "live", "generated_at": "2026-12-10T00:00:00Z", "windows": []}),
    )
    async with aiohttp.ClientSession() as session:
        client = Client(session, str(server.make_url("/")).rstrip("/"), TOKEN)
        with pytest.raises(TransportError, match="invalid_receipt"):
            await client.publish(BINDING, delivery)
