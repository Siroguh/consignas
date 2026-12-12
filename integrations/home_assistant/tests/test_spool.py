import time
from hashlib import sha256

import pytest

from custom_components.registros_camaras_v2.protocol import Binding, InvalidReceipt
from custom_components.registros_camaras_v2.spool import Spool

from .conftest import BINDING


def test_destination_or_epoch_cannot_be_rebound(spool):
    pending = spool.next_delivery("capture_event", time.time())
    other = Spool(spool.path, Binding("https://other.example.test", 42, "epoch-1"))
    with pytest.raises(ValueError, match="different destination"):
        other.open()
    assert spool.next_delivery("capture_event", time.time()) == pending


def test_blocked_capture_event_retries_identically_and_requires_exact_ack(spool):
    event = spool.next_delivery("capture_event", time.time())
    spool.fail_delivery(event, "http_409", None)
    assert spool.next_delivery("capture_event", time.time()) is None
    spool.retry_blocked()
    assert spool.next_delivery("capture_event", time.time()) == event
    ack = {
        "protocol_version": "1",
        "source_id": BINDING.source_id,
        "epoch_key": BINDING.epoch_key,
        "kind": "capture_event",
        "delivery_key": event.key,
        "custody": True,
        "capture_event_id": 9,
        "payload_sha256": sha256(event.payload).hexdigest(),
    }
    with pytest.raises(InvalidReceipt):
        spool.acknowledge_delivery(event, {**ack, "delivery_key": "other"})
    spool.acknowledge_delivery(event, ack)
    assert spool.next_delivery("capture_event", time.time()) != event
