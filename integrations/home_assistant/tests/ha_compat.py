"""Load HA before HTTP plugins and bridge the 2026.10 fixture's moved logger helper."""

from homeassistant.components import logger
from homeassistant.components.logger.helpers import _clear_logger_overwrites

logger._clear_logger_overwrites = _clear_logger_overwrites
