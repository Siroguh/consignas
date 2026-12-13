"""One diagnostic entity, with queue depth and explicit capture gaps."""

from datetime import timedelta

from homeassistant.components.sensor import SensorEntity
from homeassistant.helpers.entity import DeviceInfo, EntityCategory

from .const import DOMAIN

SCAN_INTERVAL = timedelta(seconds=15)


async def async_setup_entry(hass, entry, async_add_entities):
    async_add_entities([CaptureStatus(entry)], update_before_add=True)
    from .chambers import setup

    await setup(hass, entry, async_add_entities)


class CaptureStatus(SensorEntity):
    _attr_has_entity_name = True
    _attr_name = "Estado de captura"
    _attr_entity_category = EntityCategory.DIAGNOSTIC
    _attr_icon = "mdi:database-arrow-up"

    def __init__(self, entry):
        self.runtime = entry.runtime_data
        self._attr_unique_id = f"{entry.entry_id}_status"
        self._attr_device_info = DeviceInfo(
            identifiers={(DOMAIN, entry.entry_id)},
            name=entry.title,
            manufacturer="Registros Cámaras",
            model="Captura v2",
        )

    async def async_update(self):
        status = await self.runtime.refresh_status()
        statistics = status["native_statistics"]
        if status["storage_error"]:
            state = "storage_error"
        elif status["delivery_errors"]:
            state = "delivery_error"
        elif statistics["errors"]:
            state = "needs_attention"
        elif (
            status["gap_events"]
            or status["blocked_deliveries"]
            or status["recovery_errors"]
            or status["recorder_failures"]
        ):
            state = "needs_attention"
        elif status["memory_reports"] or status["pending_deliveries"]:
            state = "pending"
        elif statistics["caught_up"] < statistics["sensors"]:
            state = "recovering_statistics"
        else:
            state = "up_to_date"
        self._attr_native_value = state
        self._attr_extra_state_attributes = status
