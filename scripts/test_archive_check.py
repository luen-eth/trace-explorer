import hashlib
import io
import json
from http.server import ThreadingHTTPServer
from pathlib import Path
import sqlite3
import threading
import unittest
import urllib.error
import urllib.request

from archive_check import MAINNET_GENESIS, probe_archive, verify_resume
from node_probe import ProbeError
from rpc_audit_proxy import handler_for, summaries


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute("CREATE TABLE blocks (instance_id INTEGER, number INTEGER, canonical BOOLEAN)")

    def ranges(self, rows, start=0, end=9):
        self.db.executemany("INSERT INTO blocks VALUES (?, ?, ?)", rows)
        # Execute the very SQL used by the PostgreSQL snapshot, not a separate
        # Python recreation of the algorithm. Connection wrapper is PG-specific.
        sql = Path(__file__).with_name("coverage_ranges.sql").read_text()
        return self.db.execute(sql, {"instance_id": 1, "from_block": start, "to_block": end}).fetchall()

    def test_empty_range_is_one_exact_gap(self):
        self.assertEqual(self.ranges([]), [("gap", 0, 9, 10)])

    def test_internal_and_edge_gaps_are_exact(self):
        rows = [(1, n, True) for n in [2, 3, 4, 7, 8]]
        self.assertEqual(self.ranges(rows), [("gap", 0, 1, 2), ("covered", 2, 4, 3),
                         ("gap", 5, 6, 2), ("covered", 7, 8, 2), ("gap", 9, 9, 1)])

    def test_other_instances_and_orphans_cannot_fill_a_gap(self):
        self.assertEqual(self.ranges([(2, 0, True), (1, 1, False)]), [("gap", 0, 9, 10)])

    def test_duplicates_are_reported_without_hiding_contiguous_coverage(self):
        self.assertEqual(self.ranges([(1, 0, True), (1, 0, True), (1, 1, True)], end=1),
                         [("covered", 0, 1, 2), ("duplicate", 0, 0, 2)])

    def test_single_block_and_large_missing_range(self):
        self.assertEqual(self.ranges([(1, 0, True)], end=10**9),
                         [("covered", 0, 0, 1), ("gap", 1, 10**9, 10**9)])


class ResumeTests(unittest.TestCase):
    def fixtures(self, numbers=(11, 12)):
        before = {"chain": {"chain_id": 1, "instance_id": 2}, "checkpoint": {"number": 10},
                  "audit_bytes": 0, "audit_prefix_sha256": hashlib.sha256(b"").hexdigest()}
        after = {**before, "checkpoint": {"number": 12}}
        records = [{"full_block": False, "number": 10, "ok": True}]
        records += [{"full_block": True, "number": number, "ok": True} for number in numbers]
        journal = ("\n".join(json.dumps(row) for row in records) + "\n").encode()
        return before, after, journal

    def test_next_block_resume_permits_header_checks_and_batch_reordering(self):
        result = verify_resume(*self.fixtures((12, 11)))
        self.assertTrue(result["passed"])
        self.assertEqual(result["committed_body_refetches"], 0)

    def test_old_full_block_request_fails(self):
        with self.assertRaisesRegex(ProbeError, "requested again"):
            verify_resume(*self.fixtures((10, 11, 12)))

    def test_missing_start_height_fails(self):
        with self.assertRaisesRegex(ProbeError, "next uncommitted"):
            verify_resume(*self.fixtures((12,)))

    def test_chain_change_and_stale_checkpoint_fail(self):
        before, after, journal = self.fixtures()
        with self.assertRaises(ProbeError):
            verify_resume(before, before, journal)
        with self.assertRaises(ProbeError):
            verify_resume(before, {**after, "chain": {"chain_id": 1337}}, journal)

    def test_modified_prefix_or_empty_audit_cannot_pass(self):
        before, after, journal = self.fixtures()
        with self.assertRaises(ProbeError):
            verify_resume({**before, "audit_prefix_sha256": "bad"}, after, journal)
        with self.assertRaises(ProbeError):
            verify_resume(before, after, b"")

    def test_proxy_matches_batch_ids_and_never_records_response_bodies(self):
        requests = [{"id": 1, "method": "eth_getBlockByNumber", "params": ["0xa", True]},
                    {"id": 2, "method": "eth_getBlockByNumber", "params": ["latest", False]}]
        responses = [{"id": 2, "result": {"number": "0xb"}},
                     {"id": 1, "result": {"number": "0xa", "untrusted": "provider-credential"}}]
        rows = summaries(requests, responses)
        self.assertEqual(rows[0], {"method": "eth_getBlockByNumber", "full_block": True, "number": 10, "ok": True})
        self.assertNotIn("provider-credential", json.dumps(rows))
        self.assertFalse(rows[1]["full_block"])

    def test_failed_old_body_attempt_remains_auditable(self):
        request = {"id": 1, "method": "eth_getBlockByNumber", "params": ["0xa", True]}
        self.assertEqual(summaries(request, {"id": 1, "error": {"code": -1}})[0]["number"], 10)


class ArchiveTests(unittest.TestCase):
    def test_wrong_network_is_rejected_before_historical_reads(self):
        class Client:
            def rpc(self, *_args):
                return "0x539"
        with self.assertRaisesRegex(ProbeError, "mainnet"):
            probe_archive(Client(), "unused")

    def test_missing_historical_receipt_cannot_pass(self):
        hash_ = "0x" + "ab" * 32
        class Client:
            def rpc(self, _url, method, params):
                if method == "eth_chainId": return "0x1"
                if method == "eth_getBlockByNumber":
                    if params[0] == "0x0": return {"hash": MAINNET_GENESIS}
                    return {"number": params[0], "hash": hash_, "transactions": [{"hash": hash_, "from": "0x" + "12" * 20}]}
                return None
        with self.assertRaisesRegex(ProbeError, "historical receipt"):
            probe_archive(Client(), "unused")


class RelayHttpTests(unittest.TestCase):
    def setUp(self):
        self.journal = io.StringIO()
        self.requests = []
        owner = self
        class Upstream:
            def fetch(self, _url, request):
                owner.requests.append(request)
                return {"jsonrpc": "2.0", "id": request["id"], "result": {"number": "0xb"}}
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), handler_for("unused", self.journal, Upstream()))
        self.thread = threading.Thread(target=lambda: self.server.serve_forever(poll_interval=0.01), daemon=True)
        self.thread.start()

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=1)

    def request(self, method):
        body = json.dumps({"jsonrpc": "2.0", "id": 7, "method": method, "params": ["0xb", True]}).encode()
        request = urllib.request.Request(f"http://127.0.0.1:{self.server.server_port}", data=body,
                                         headers={"Content-Type": "application/json"})
        return urllib.request.urlopen(request, timeout=2)

    def test_http_read_is_forwarded_and_journaled(self):
        with self.request("eth_getBlockByNumber") as response:
            self.assertEqual(json.load(response)["result"]["number"], "0xb")
        record = json.loads(self.journal.getvalue())
        self.assertEqual(record["number"], 11)
        self.assertTrue(record["full_block"])
        self.assertEqual(len(self.requests), 1)

    def test_transaction_submission_never_reaches_upstream(self):
        with self.assertRaises(urllib.error.HTTPError) as error:
            self.request("eth_sendRawTransaction")
        self.assertEqual(error.exception.code, 502)
        self.assertEqual(self.requests, [])
        self.assertEqual(self.journal.getvalue(), "")


if __name__ == "__main__":
    unittest.main()
