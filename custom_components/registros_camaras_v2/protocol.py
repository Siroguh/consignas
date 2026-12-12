"""Frozen reports, destination binding and strict custody receipts."""

import json
from dataclasses import dataclass
from hashlib import sha256
from urllib.parse import urlsplit, urlunsplit

from .const import MAX_BATCH_BYTES


class InvalidReceipt(ValueError):
    """The server did not prove custody of this exact batch."""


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
class Batch:
    key: str
    lane: str
    payload: bytes
    count: int
    attempts: int = 0


@dataclass(frozen=True)
class Delivery:
    key: str
    kind: str
    payload: bytes


def validate_delivery(binding: Binding, delivery: Delivery, receipt: object) -> bool:
    if delivery.kind in ("live_windows", "history_windows"):
        from .windows import validate

        validate(binding, delivery, receipt)
        return False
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
    field = "page_id" if delivery.kind == "history_page" else "capture_event_id"
    if type(receipt.get(field)) is not int or receipt[field] < 1:
        raise InvalidReceipt("Missing evidence identity")
    if delivery.kind == "capture_event":
        return False
    page = json.loads(delivery.payload)
    if type(receipt.get("import_id")) is not int or receipt["import_id"] < 1:
        raise InvalidReceipt("Missing import identity")
    if type(receipt.get("sequence")) is not int or type(receipt.get("completed")) is not bool:
        raise InvalidReceipt("Invalid checkpoint types")
    if any(receipt.get(k) != page[k] for k in ("sequence", "cursor_after", "completed")):
        raise InvalidReceipt("Checkpoint does not match local custody")
    if receipt.get("compacted") is True:
        return validate_compacted(receipt)
    batch = page["batch"]
    if batch is None:
        if receipt.get("batch") is not None:
            raise InvalidReceipt("Unexpected batch receipt")
        return False
    # Pages freeze the canonical embedded envelope before any network request...
    return validate_receipt(
        binding,
        Batch(batch["batch_key"], "history", encode(batch), len(batch["items"])),
        receipt.get("batch"),
    )


def envelope(binding: Binding, key: str, lane: str, reports: list[bytes]) -> bytes:
    header = encode(
        {
            "protocol_version": "1",
            "batch_key": key,
            "epoch_key": binding.epoch_key,
            "lane": lane,
        }
    )
    return header[:-1] + b',"items":[' + b",".join(reports) + b"]}"


def validate_receipt(binding: Binding, batch: Batch, receipt: object) -> bool:
    """Return whether any accepted item needs review; never accept an incomplete ACK."""
    expected = {
        "protocol_version": "1",
        "source_id": binding.source_id,
        "epoch_key": binding.epoch_key,
        "batch_key": batch.key,
        "lane": batch.lane,
        "payload_sha256": sha256(batch.payload).hexdigest(),
        "custody": True,
        "item_count": batch.count,
    }
    if not isinstance(receipt, dict) or any(
        type(receipt.get(key)) is not type(value) or receipt[key] != value
        for key, value in expected.items()
    ):
        raise InvalidReceipt("Receipt does not identify this batch")
    if type(receipt.get("batch_id")) is not int or receipt["batch_id"] < 1:
        raise InvalidReceipt("Missing receipt identity")
    if receipt.get("compacted") is True:
        return validate_compacted(receipt)
    items = receipt.get("items")
    if not isinstance(items, list) or len(items) != batch.count:
        raise InvalidReceipt("Incomplete item receipts")
    review = False
    for ordinal, item in enumerate(items):
        if (
            not isinstance(item, dict)
            or type(item.get("ordinal")) is not int
            or item["ordinal"] != ordinal
        ):
            raise InvalidReceipt("Invalid item order")
        disposition = item.get("disposition")
        if disposition == "quarantined":
            if not isinstance(item.get("error"), str) or not item["error"]:
                raise InvalidReceipt("Missing quarantine reason")
        elif disposition in ("new", "duplicate", "conflict"):
            if any(
                type(item.get(k)) is not int or item[k] < 1 for k in ("reading_id", "variant_id")
            ):
                raise InvalidReceipt("Missing evidence references")
        else:
            raise InvalidReceipt("Unknown disposition")
        review |= disposition in ("quarantined", "conflict")
    if len(batch.payload) > MAX_BATCH_BYTES:
        raise InvalidReceipt("Invalid local batch")
    return review


def validate_compacted(receipt):
    if (
        receipt.get("retention") != "five-minute-sample-mean-v1"
        or type(receipt.get("review_required")) is not bool
    ):
        raise InvalidReceipt("Missing compacted custody disposition")
    return receipt["review_required"]
