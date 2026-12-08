"""Diagnostics omit tokens, URLs and original sensor payloads."""


async def async_get_config_entry_diagnostics(hass, entry):
    return {
        "protocol_version": "1",
        "selected_sensor_count": len(entry.data["entities"]),
        "capture": await entry.runtime_data.refresh_status(),
    }
