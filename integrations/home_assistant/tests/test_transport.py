import aiohttp
import pytest
from aiohttp import web

from custom_components.registros_camaras_v2.protocol import Batch, envelope
from custom_components.registros_camaras_v2.transport import Client, TransportError

from .conftest import BINDING, TOKEN, receipt, report


async def test_real_http_sends_exact_bytes_and_requires_matching_ack(
    aiohttp_server, socket_enabled
):
    batch = Batch("batch-1", "live", envelope(BINDING, "batch-1", "live", [report()[1]]), 1)

    async def accept(request):
        assert request.headers["Authorization"] == f"Bearer {TOKEN}"
        assert await request.read() == batch.payload
        return web.json_response(receipt(batch))

    app = web.Application()
    app.router.add_post("/api/ingestion/batches", accept)
    server = await aiohttp_server(app)
    async with aiohttp.ClientSession() as session:
        client = Client(session, str(server.make_url("/")).rstrip("/"), TOKEN)
        assert await client.send(BINDING, batch) == receipt(batch)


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
    app.router.add_post("/api/ingestion/batches", wrong)
    server = await aiohttp_server(app)
    batch = Batch("batch-1", "live", envelope(BINDING, "batch-1", "live", [report()[1]]), 1)
    async with aiohttp.ClientSession() as session:
        client = Client(session, str(server.make_url("/")).rstrip("/"), TOKEN)
        with pytest.raises(TransportError, match="invalid_receipt"):
            await client.send(BINDING, batch)
