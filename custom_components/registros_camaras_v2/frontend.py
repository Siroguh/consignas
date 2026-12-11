"""Ship and register the cards with the same HACS integration release."""

from pathlib import Path

from homeassistant.components.http import StaticPathConfig
from homeassistant.components.lovelace.const import LOVELACE_DATA
from homeassistant.components.lovelace.resources import ResourceStorageCollection
from homeassistant.loader import async_get_integration
from homeassistant.setup import async_when_setup_or_start

from .const import DOMAIN

RESOURCE = "/consignas/consignas-cards.js"


async def setup(hass):
    await hass.http.async_register_static_paths(
        [
            StaticPathConfig(
                RESOURCE, str(Path(__file__).parent / "frontend" / "consignas-cards.js"), False
            )
        ]
    )

    async def register_resources(*_):
        data = hass.data.get(LOVELACE_DATA)
        if data is None or not isinstance(data.resources, ResourceStorageCollection):
            return
        resources = data.resources
        await resources.async_get_info()
        version = (await async_get_integration(hass, DOMAIN)).version
        url = f"{RESOURCE}?v={version}"
        existing = [r for r in resources.async_items() if r["url"].split("?")[0] == RESOURCE]
        if existing:
            if existing[0]["url"] != url:
                await resources.async_update_item(
                    existing[0]["id"], {"url": url, "res_type": "module"}
                )
            for duplicate in existing[1:]:
                await resources.async_delete_item(duplicate["id"])
        else:
            await resources.async_create_item({"url": url, "res_type": "module"})

    async_when_setup_or_start(hass, "lovelace", register_resources)
