"""Operational chamber entities, independent from physical capture sensors."""

import asyncio
import logging
from datetime import timedelta
from decimal import Decimal

from homeassistant.components.sensor import SensorEntity
from homeassistant.const import CONF_URL
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.entity import DeviceInfo
from homeassistant.helpers.update_coordinator import (
    CoordinatorEntity,
    DataUpdateCoordinator,
    UpdateFailed,
)

from .const import DOMAIN
from .management import CONF_OPERATOR_TOKEN, CONF_OPERATOR_URL, OperatorClient


async def setup(hass, entry, async_add_entities):
    if not entry.options.get(CONF_OPERATOR_TOKEN):
        return
    coordinator = Chambers(hass, entry)
    known = set()

    def discover():
        fresh = set(coordinator.data or {}) - known
        async_add_entities([ChamberState(coordinator, entry, key) for key in sorted(fresh)])
        known.update(fresh)

    entry.async_on_unload(coordinator.async_add_listener(discover))
    await coordinator.async_refresh()


class Chambers(DataUpdateCoordinator):
    def __init__(self, hass, entry):
        super().__init__(
            hass,
            logging.getLogger(__name__),
            name="Consignas cámaras",
            update_interval=timedelta(seconds=60),
            config_entry=entry,
        )
        self.entry = entry

    async def _async_update_data(self):
        if self.entry.options.get(CONF_OPERATOR_URL) != self.entry.data[CONF_URL]:
            raise UpdateFailed("Configura la clave de operador para este destino.")
        client = OperatorClient(
            async_get_clientsession(self.hass),
            self.entry.data[CONF_URL],
            self.entry.options[CONF_OPERATOR_TOKEN],
        )
        chambers = []
        page = 1
        while True:
            reply = await client.request("GET", "/chambers", query={"per_page": 100, "page": page})
            if not reply["ok"]:
                raise UpdateFailed(f"Consignas HTTP {reply['status']}")
            data = reply["result"]
            chambers.extend(row for row in data["data"] if row["kind"] != "terminal")
            if not data.get("next_page_url"):
                break
            page += 1
        semaphore = asyncio.Semaphore(4)

        async def state(chamber):
            async with semaphore:
                reply = await client.request("GET", f"/chambers/{chamber['id']}/setpoint")
                if not reply["ok"] or not reply["result"].get("state"):
                    return chamber["id"], {"chamber": chamber, "state": None}
                return chamber["id"], {"chamber": chamber, **reply["result"]}

        return dict(await asyncio.gather(*(state(chamber) for chamber in chambers)))


class ChamberState(CoordinatorEntity, SensorEntity):
    _attr_has_entity_name = True
    _attr_name = "Consigna"
    _attr_translation_key = "setpoint"
    _attr_icon = "mdi:thermometer-auto"

    def __init__(self, coordinator, entry, chamber):
        super().__init__(coordinator)
        self.chamber = chamber
        self._attr_unique_id = f"{entry.entry_id}_chamber_{chamber}_setpoint"
        name = coordinator.data[chamber]["chamber"]["name"]
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, f"{entry.entry_id}_chamber_{chamber}")},
            name=f"Consignas {name}",
            manufacturer="Consignas",
            model="Cámara",
        )

    @property
    def available(self):
        return super().available and bool(
            (self.coordinator.data or {}).get(self.chamber, {}).get("state")
        )

    @property
    def native_value(self):
        data = (self.coordinator.data or {}).get(self.chamber, {})
        return (data.get("state") or {}).get("mode")

    @property
    def extra_state_attributes(self):
        data = (self.coordinator.data or {}).get(self.chamber, {})
        state = data.get("state") or {}
        participants = state.get("participants", [])
        return {
            "chamber_id": self.chamber,
            "location_id": data.get("chamber", {}).get("code"),
            "revision": data.get("revision"),
            "active_lots": len(participants) if state else None,
            "quantity": sum(int(Decimal(p["quantity"])) for p in participants) if state else None,
            "reference_lot_id": state.get("reference_lot_id"),
            "manual_active": state.get("active_manual_id") is not None,
            "outside_plan": data.get("outside_plan"),
            "pending_since": state.get("pending_since"),
            "applied_at": state.get("applied_at"),
            "nominal": state.get("nominal"),
            "next_stage_on": state.get("next_stage_on"),
            "limits": state.get("applied"),
        }
