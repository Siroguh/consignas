"""Summary deliveries, destination binding and strict custody receipts."""

import json
from dataclasses import dataclass
from hashlib import sha256
from urllib.parse import urlsplit, urlunsplit


class InvalidReceipt(ValueError):
    """The server did not prove custody of this delivery."""


def normalize_url(value: str) -> str:
    parts = urlsplit(value.strip())
    if (
        parts.scheme != "https"
        or not parts.hostname
        or parts.username is not None
        or parts.password is not None
        or parts.query
        or parts.fragment
    ):
        raise ValueError("An HTTPS application URL without credentials is required")
    return urlunsplit((parts.scheme, parts.netloc.lower(), parts.path.rstrip("/"), "", ""))


def encode(value: object) -> bytes:
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


@dataclass(frozen=True)
class Binding:
    url: str
    source_id: int
    epoch_key: str

    def __post_init__(self):
        if self.url != normalize_url(self.url):
            raise ValueError("URL must be normalized")
        if type(self.source_id) is not int or self.source_id < 1:
            raise ValueError("Invalid source")
        if not self.epoch_key.strip() or len(self.epoch_key.encode()) > 255:
            raise ValueError("Invalid epoch")

    def identity(self) -> str:
        return encode([self.url, self.source_id, self.epoch_key]).decode()


@dataclass(frozen=True)
class Delivery:
    key: str
    kind: str
    payload: bytes


def validate_delivery(binding: Binding, delivery: Delivery, receipt: object) -> None:
    if delivery.kind in ("live_windows", "history_windows"):
        from .windows import validate

        validate(binding, delivery, receipt)
        return
    expected = {
        "protocol_version": "1",
        "source_id": binding.source_id,
        "epoch_key": binding.epoch_key,
        "kind": delivery.kind,
        "delivery_key": delivery.key,
        "custody": True,
        "payload_sha256": sha256(delivery.payload).hexdigest(),
    }
    if not isinstance(receipt, dict) or any(
        type(receipt.get(k)) is not type(v) or receipt[k] != v for k, v in expected.items()
    ):
        raise InvalidReceipt("Receipt does not identify this recovery delivery")
    field = "capture_event_id"
    if type(receipt.get(field)) is not int or receipt[field] < 1:
        raise InvalidReceipt("Missing evidence identity")
