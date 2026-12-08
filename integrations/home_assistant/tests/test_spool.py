import json
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from copy import deepcopy
from pathlib import Path

import pytest

from custom_components.registros_camaras_v2.protocol import Binding, InvalidReceipt
from custom_components.registros_camaras_v2.spool import CapacityError, Spool

from .conftest import BINDING, receipt, report


def test_frozen_batch_survives_restart_and_lost_ack(spool):
    spool.append([report("a"), report("b")])
    batch = spool.next_batch("live", time.time())
    restarted = Spool(spool.path, BINDING)
    restarted.open()
    retry = restarted.next_batch("live", time.time())
    assert retry == batch
    assert len(json.loads(retry.payload)["items"]) == 2
    assert restarted.status()["gap_events"] == 1
    restarted.acknowledge(retry, receipt(retry))
    assert restarted.status()["pending_reports"] == 0
    assert restarted.status()["last_ack"] is not None


@pytest.mark.parametrize(
    "field,value",
    [
        ("custody", False),
        ("source_id", 99),
        ("lane", "history"),
        ("payload_sha256", "wrong"),
        ("epoch_key", "another"),
        ("item_count", 3),
        ("batch_key", "another"),
        ("source_id", True),
    ],
)
def test_incorrect_ack_never_removes_custody(spool, field, value):
    spool.append([report()])
    batch = spool.next_batch("live", time.time())
    invalid = receipt(batch)
    invalid[field] = value
    with pytest.raises(InvalidReceipt):
        spool.acknowledge(batch, invalid)
    assert spool.status()["pending_reports"] == 1


def test_missing_or_duplicated_item_ack_is_rejected(spool):
    spool.append([report("a"), report("b")])
    batch = spool.next_batch("live", time.time())
    for items in [[], [receipt(batch)["items"][0]] * 2]:
        invalid = deepcopy(receipt(batch))
        invalid["items"] = items
        with pytest.raises(InvalidReceipt):
            spool.acknowledge(batch, invalid)
    assert spool.status()["pending_reports"] == 2


def test_quarantine_ack_retains_local_review_evidence(spool):
    spool.append([report()])
    batch = spool.next_batch("live", time.time())
    spool.acknowledge(batch, receipt(batch, "quarantined"))
    assert spool.status()["pending_reports"] == 0
    assert spool.status()["review_batches"] == 1
    with spool.connect() as db:
        assert db.execute("SELECT payload FROM batches").fetchone()[0] == batch.payload


def test_blocked_batch_does_not_hold_up_following_reports(spool):
    spool.append([report("first")])
    blocked = spool.next_batch("live", time.time())
    spool.fail(blocked, "http_409", None)
    spool.append([report("second")])
    next_batch = spool.next_batch("live", time.time())
    assert next_batch.key != blocked.key
    assert json.loads(next_batch.payload)["items"][0]["event_key"] == "second"
    spool.acknowledge(next_batch, receipt(next_batch))
    spool.retry_blocked()
    assert spool.next_batch("live", time.time()).payload == blocked.payload


def test_history_quota_reserves_capacity_for_live(spool, monkeypatch):
    monkeypatch.setattr("custom_components.registros_camaras_v2.spool.MAX_HISTORY_BYTES", 1)
    with pytest.raises(CapacityError):
        spool.append([report("historical")], "history")
    spool.append([report("live")])
    assert spool.status()["pending_reports"] == 1


def test_retry_of_committed_append_does_not_need_extra_capacity(spool, monkeypatch):
    row = report()
    monkeypatch.setattr(
        "custom_components.registros_camaras_v2.spool.MAX_PENDING_BYTES", len(row[1])
    )
    spool.append([row])
    spool.append([row])
    assert spool.status()["pending_reports"] == 1
    with pytest.raises(CapacityError):
        spool.append([report("other")])


def test_destination_or_epoch_cannot_be_rebound(spool):
    spool.append([report()])
    other = Spool(spool.path, Binding("https://other.example.test", 42, "epoch-1"))
    with pytest.raises(ValueError, match="different destination"):
        other.open()
    assert spool.status()["pending_reports"] == 1


def test_concurrent_append_keeps_distinct_equal_reports(spool):
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = [pool.submit(spool.append, [report(f"report-{i}")]) for i in range(10)]
        for result in results:
            result.result()
    assert spool.status()["pending_reports"] == 10


def test_process_exit_after_commit_keeps_exact_payload(tmp_path):
    path = tmp_path / "crash.sqlite3"
    script = """
import os,sys
from pathlib import Path
from custom_components.registros_camaras_v2.spool import Spool
from custom_components.registros_camaras_v2.protocol import Binding
s=Spool(Path(sys.argv[1]), Binding('https://app.example.test',42,'epoch-1'))
s.open()
s.append([('crash',b'{"event_key":"crash","state":"5"}')])
s.next_batch('live',1)
os._exit(0)
"""
    subprocess.run(
        [sys.executable, "-c", script, str(path)],
        cwd=Path(__file__).resolve().parents[3],
        check=True,
    )
    reopened = Spool(path, BINDING)
    reopened.open()
    batch = reopened.next_batch("live", time.time())
    assert json.loads(batch.payload)["items"] == [{"event_key": "crash", "state": "5"}]
    assert reopened.status()["gap_events"] == 1


def test_corrupt_local_evidence_is_not_sent(spool):
    spool.append([report()])
    with spool.connect() as db:
        db.execute("UPDATE reports SET payload=?", (b"{}",))
    with pytest.raises(ValueError, match="integrity check"):
        spool.next_batch("live", time.time())
    assert spool.status()["pending_reports"] == 1
