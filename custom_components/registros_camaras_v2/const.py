"""Capture and transport limits; these do not change sensor sampling."""

DOMAIN = "registros_camaras_v2"
CONF_SOURCE_ID = "source_id"
CONF_CUSTODY_URL = "custody_url"
CONF_EPOCH_KEY = "epoch_key"
CONF_ENTITIES = "entities"
MAX_DELIVERY_BYTES = 900_000
MAX_MEMORY_ITEMS = 10_000
MAX_MEMORY_BYTES = 16 * 1024 * 1024
MAX_HISTORY_BYTES = 64 * 1024 * 1024
FLUSH_INTERVAL = 0.25
SEND_INTERVAL = 1.0
