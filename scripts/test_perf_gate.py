"""Unit tests for scripts/perf_gate.py (standard library only)."""

from __future__ import annotations

import io
import threading
import unittest
from contextlib import redirect_stderr

from perf_gate import (
    GateError,
    Workload,
    build_workloads,
    discover,
    main,
    nearest_rank,
    normalize_base_url,
    percentile_95,
    report_lines,
    result_payload,
    run_gate,
    validate_search,
    validate_transaction_detail,
)


class NearestRankTest(unittest.TestCase):
    def test_single_sample(self) -> None:
        self.assertEqual(nearest_rank([7.5], 95.0), 7.5)

    def test_exact_rank_for_one_hundred_samples(self) -> None:
        values = [float(value) for value in range(1, 101)]
        self.assertEqual(nearest_rank(values, 95.0), 95.0)

    def test_rounds_the_rank_up(self) -> None:
        # ceil(0.95 * 20) = 19 -> the 19th value, not an interpolation.
        values = [float(value) for value in range(1, 21)]
        self.assertEqual(nearest_rank(values, 95.0), 19.0)

    def test_p95_accepts_unsorted_input_and_does_not_mutate_it(self) -> None:
        values = [30.0, 10.0, 20.0]
        self.assertEqual(percentile_95(values), 30.0)
        self.assertEqual(values, [30.0, 10.0, 20.0])

    def test_rejects_empty_and_out_of_range(self) -> None:
        with self.assertRaises(ValueError):
            percentile_95([])
        with self.assertRaises(ValueError):
            nearest_rank([1.0], 0.0)
        with self.assertRaises(ValueError):
            nearest_rank([1.0], 101.0)


class BaseUrlTest(unittest.TestCase):
    def test_accepts_loopback_and_strips_a_trailing_slash(self) -> None:
        self.assertEqual(
            normalize_base_url("http://127.0.0.1:8081/"),
            "http://127.0.0.1:8081",
        )

    def test_rejects_a_path_because_the_prefix_is_fixed(self) -> None:
        with self.assertRaises(ValueError):
            normalize_base_url("http://127.0.0.1:8081/api/v1")

    def test_rejects_a_missing_scheme(self) -> None:
        with self.assertRaises(ValueError):
            normalize_base_url("127.0.0.1:8081")


class FakeTransport:
    """Deterministic transport: payload by path, configurable failures."""

    def __init__(self, payload, latency_ms=1.0, failures=0) -> None:
        self.payload = payload
        self.latency_ms = latency_ms
        self.failures = failures
        self.lock = threading.Lock()

    def fetch(self, path):
        with self.lock:
            should_fail = self.failures > 0
            if should_fail:
                self.failures -= 1
        if should_fail:
            raise GateError("injected failure")
        return self.payload, self.latency_ms


class DiscoveryTest(unittest.TestCase):
    def test_discovers_seeded_fixtures_and_builds_exact_paths(self) -> None:
        payloads = {
            "/blocks?limit=1": {"items": [{"number": 30, "hash": "0xblock"}]},
            "/transactions?limit=1": {
                "items": [{"hash": "0xtx", "from": "0xabc"}]
            },
            "/tokens?limit=1": {"items": [{"address": "0xtoken"}]},
        }

        class Router(FakeTransport):
            def fetch(self, path):
                return payloads[path], 0.5

        discovery = discover(Router(None))
        self.assertEqual(discovery.block_number, 30)
        workloads = build_workloads(discovery)
        paths = {workload.name: workload.path for workload in workloads}
        self.assertEqual(paths["blocks"], "/blocks?limit=25")
        self.assertEqual(paths["transaction"], "/transactions/0xtx")
        self.assertEqual(paths["address"], "/addresses/0xabc")
        self.assertEqual(paths["token"], "/tokens/0xtoken")
        self.assertEqual(paths["search"], "/search?q=0xtx")

    def test_empty_items_is_an_explicit_failure(self) -> None:
        transport = FakeTransport({"items": []})
        with self.assertRaises(GateError):
            discover(transport)

    def test_transaction_detail_mismatch_is_invalid(self) -> None:
        check = validate_transaction_detail("0xabc")
        with self.assertRaises(GateError):
            check({"transaction": {"hash": "0xdef"}})
        with self.assertRaises(GateError):
            check({"receipt": {}})
        check({"transaction": {"hash": "0xABC"}})

    def test_search_requires_a_result_matching_the_query_hash(self) -> None:
        check = validate_search("0xabc")
        check(
            {
                "kind": "transaction",
                "results": [
                    {"hash": "0xABC", "type": "transfer", "block_number": 7}
                ],
            }
        )
        with self.assertRaises(GateError):
            check(
                {
                    "kind": "transaction",
                    "results": [
                        {"hash": "0xdef", "type": "transfer", "block_number": 7}
                    ],
                }
            )
        with self.assertRaises(GateError):
            check({"kind": "transaction", "results": []})
        with self.assertRaises(GateError):
            check({"kind": "transaction", "results": [{"hash": None}]})


def demo_workload(budget_ms: float = 300.0) -> Workload:
    return Workload(
        name="demo",
        path="/demo",
        budget_ms=budget_ms,
        validate=lambda payload: None,
    )


class GateFailureTest(unittest.TestCase):
    def test_missing_samples_fail_even_when_the_budget_would_pass(self) -> None:
        transport = FakeTransport({"ok": True}, latency_ms=1.0, failures=3)
        results = run_gate(transport, [demo_workload()], iterations=5, concurrency=2)
        result = results[0]
        self.assertEqual(result.samples, 2)
        self.assertEqual(result.failures, 3)
        self.assertFalse(result.passed)
        self.assertTrue(any("failed sample" in reason for reason in result.reasons))

    def test_p95_over_budget_fails(self) -> None:
        transport = FakeTransport({"ok": True}, latency_ms=301.0)
        results = run_gate(transport, [demo_workload()], iterations=5, concurrency=1)
        result = results[0]
        self.assertEqual(result.samples, 5)
        self.assertFalse(result.passed)
        self.assertAlmostEqual(result.p95_ms, 301.0)
        self.assertTrue(any("p95" in reason for reason in result.reasons))

    def test_exact_sample_count_and_passing_report(self) -> None:
        transport = FakeTransport({"ok": True}, latency_ms=2.0)
        results = run_gate(transport, [demo_workload()], iterations=7, concurrency=3)
        result = results[0]
        self.assertEqual(result.samples, 7)
        self.assertEqual(result.failures, 0)
        self.assertTrue(result.passed)
        self.assertEqual(result.reasons, ())

    def test_reports_an_aggregate_error_rate_regardless_of_pass(self) -> None:
        base_url = "http://127.0.0.1:8081"
        passing = run_gate(
            FakeTransport({"ok": True}, latency_ms=2.0),
            [demo_workload()],
            iterations=4,
            concurrency=2,
        )
        payload = result_payload(base_url, passing, 4, 2)
        self.assertEqual(payload["overall"], "pass")
        self.assertEqual(payload["attempted"], 4)
        self.assertEqual(payload["failed"], 0)
        self.assertEqual(payload["error_rate"], 0.0)
        lines = report_lines(base_url, passing, 4, 2)
        self.assertTrue(any("error rate 0.0%" in line for line in lines))

        failing = run_gate(
            FakeTransport({"ok": True}, latency_ms=2.0, failures=1),
            [demo_workload()],
            iterations=4,
            concurrency=1,
        )
        payload = result_payload(base_url, failing, 4, 1)
        self.assertEqual(payload["overall"], "fail")
        self.assertEqual(payload["attempted"], 4)
        self.assertEqual(payload["failed"], 1)
        self.assertAlmostEqual(payload["error_rate"], 0.25)
        self.assertTrue(
            any("error rate 25.0%" in line for line in report_lines(base_url, failing, 4, 1))
        )

    def test_fractional_budget_keeps_its_value_in_the_report(self) -> None:
        base_url = "http://127.0.0.1:8081"
        results = run_gate(
            FakeTransport({"ok": True}, latency_ms=2.0),
            [demo_workload(300.5)],
            iterations=2,
            concurrency=1,
        )
        lines = report_lines(base_url, results, 2, 1)
        self.assertTrue(any("300.5" in line for line in lines))


class CommandLineTest(unittest.TestCase):
    def test_rejects_nan_and_infinite_limits(self) -> None:
        cases = (
            ("--detail-budget-ms", "nan"),
            ("--detail-budget-ms", "inf"),
            ("--search-budget-ms", "nan"),
            ("--search-budget-ms", "inf"),
            ("--timeout", "nan"),
            ("--timeout", "inf"),
            ("--timeout", "0"),
            ("--detail-budget-ms", "-1"),
            ("--search-budget-ms", "0"),
        )
        for flag, value in cases:
            with self.subTest(flag=flag, value=value):
                with redirect_stderr(io.StringIO()):
                    with self.assertRaises(SystemExit) as caught:
                        main([flag, value])
                self.assertEqual(caught.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
