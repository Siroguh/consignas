"""Lightweight capture for the Laravel/PostgreSQL application."""

import logging
import sqlite3

from homeassistant.config_entries import ConfigEntry
from homeassistant.const import EVENT_HOMEASSISTANT_STOP, Platform
from homeassistant.core import HomeAssistant
from homeassistant.exceptions import ConfigEntryError, ConfigEntryNotReady
from homeassistant.helpers import config_validation as cv

from .const import DOMAIN
from .runtime import Runtime
from .transport import TransportError

CONFIG_SCHEMA = cv.config_entry_only_config_schema(DOMAIN)
PLATFORMS = [Platform.SENSOR, Platform.BUTTON]
_LOGGER = logging.getLogger(__name__)
type CaptureEntry = ConfigEntry[Runtime]


async def async_setup(hass, config):
    from . import frontend, management

    management.register(hass)
    await frontend.setup(hass)
    return True


async def async_setup_entry(hass: HomeAssistant, entry: CaptureEntry) -> bool:
    runtime = Runtime(hass, entry)
    try:
        await runtime.start()
    except TransportError as err:
        raise ConfigEntryNotReady("Sensor catalogue unavailable") from err
    except (OSError, sqlite3.Error) as err:
        raise ConfigEntryNotReady("Local capture storage is unavailable") from err
    except ValueError as err:
        raise ConfigEntryError("Stored capture belongs to another destination or schema") from err
    entry.runtime_data = runtime

    async def options_updated(hass, entry):
        await hass.config_entries.async_reload(entry.entry_id)

    entry.async_on_unload(entry.add_update_listener(options_updated))

    async def shutdown(_event):
        try:
            await runtime.stop()
        except Exception:
            _LOGGER.error("Could not finish saving capture during shutdown; inspect local storage")

    entry.async_on_unload(hass.bus.async_listen_once(EVENT_HOMEASSISTANT_STOP, shutdown))
    try:
        await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    except BaseException:
        await runtime.stop()
        raise
    return True


async def async_unload_entry(hass: HomeAssistant, entry: CaptureEntry) -> bool:
    try:
        await entry.runtime_data.stop()
    except Exception as err:
        raise ConfigEntryError("Pending capture could not be saved; unload stopped") from err
    unloaded = await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
    if not unloaded:
        entry.runtime_data.stopping = False
        await entry.runtime_data.start()
    return unloaded
