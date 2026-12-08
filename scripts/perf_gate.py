#!/usr/bin/env python3
"""Read-path latency gate for the explorer API.

The gate talks to a *seeded* stack (the isolated test stack, or any backend that
already holds the fixture scenario data). It discovers one block, transaction,
address and token from the API itself, then times a conservative number of exact
requests per endpoint with bounded concurrency. Every sample must complete, decode
and validate, and the nearest-rank p95 must stay inside its budget.

Latency is measured around the whole HTTP exchange: the timer starts before the
connection is opened and stops after the complete body has been read. JSON decoding
and validation happen after the timer has stopped.

Exit status:

* 0 - every workload produced exactly ``--iterations`` valid samples and the p95
  is within budget;
* 1 - a sample was missing, failed or invalid, or a p95 exceeded its budget;
* 2 - the command line or the base URL is invalid.

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

# The API base path is fixed: /api/v1 on the backend's own port.
API_PREFIX = "/api/v1"

DEFAULT_BASE_URL = "http://127.0.0.1:8081"
DEFAULT_ITERATIONS = 30
DEFAULT_CONCURRENCY = 4
DEFAULT_TIMEOUT_SECONDS = 5.0

# Budgets mirror the documented read-path targets.
DETAIL_BUDGET_MS = 300.0
SEARCH_BUDGET_MS = 500.0


class GateError(RuntimeError):
    """A discovery request, a timed request or a sample was unusable."""


@dataclass(frozen=True)
class Workload:
    """One timed endpoint: an exact path, a budget and a shape check."""

    name: str
    path: str
    budget_ms: float
    validate: Callable[[Any], None]


@dataclass(frozen=True)
class WorkloadResult:
    name: str
    path: str
    budget_ms: float
    samples: int
    failures: int
    p50_ms: Optional[float]
    p95_ms: Optional[float]
    max_ms: Optional[float]
    reasons: Tuple[str, ...]

    @property
    def passed(self) -> bool:
        return not self.reasons


# --------------------------------------------------------------------------
# Statistics
# --------------------------------------------------------------------------


def nearest_rank(ordered: Sequence[float], percentile: float) -> float:
    """Nearest-rank percentile of an already sorted, non-empty sequence."""

    if not ordered:
        raise ValueError("nearest_rank needs at least one sample")
    if not 0.0 < percentile <= 100.0:
        raise ValueError("percentile must be in (0, 100]")
    rank = max(1, math.ceil(percentile / 100.0 * len(ordered)))
    return ordered[rank - 1]


def percentile_95(values: Sequence[float]) -> float:
    """Nearest-rank p95 of unsorted samples."""

    if not values:
        raise ValueError("percentile_95 needs at least one sample")
    return nearest_rank(sorted(values), 95.0)


# --------------------------------------------------------------------------
# HTTP transport
# --------------------------------------------------------------------------


class HttpTransport:
    """Times GET requests against ``base_url + /api/v1``."""

    def __init__(self, base_url: str, prefix: str, timeout_s: float) -> None:
        self._base_url = base_url.rstrip("/")
        self._prefix = prefix
        self._timeout_s = timeout_s

    def fetch(self, path: str) -> Tuple[Any, float]:
        if not path.startswith("/"):
            raise GateError(f"workload path must be absolute: {path!r}")
        url = f"{self._base_url}{self._prefix}{path}"

        started = time.perf_counter()
        try:
            with urllib.request.urlopen(url, timeout=self._timeout_s) as response:
                body = response.read()
        except urllib.error.HTTPError as exc:
            raise GateError(f"GET {url} returned HTTP {exc.code}") from exc
        except (urllib.error.URLError, OSError, TimeoutError) as exc:
            raise GateError(f"GET {url} failed: {exc}") from exc
        latency_ms = (time.perf_counter() - started) * 1000.0

        # Decoding is deliberately outside the latency window.
        try:
            payload = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise GateError(f"GET {url} returned invalid JSON: {exc}") from exc

        return payload, latency_ms


# --------------------------------------------------------------------------
# Payload validation
# --------------------------------------------------------------------------


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise GateError(message)


def _non_empty_items(payload: Any, where: str) -> List[Any]:
    _require(isinstance(payload, dict), f"{where}: expected a JSON object")
    items = payload.get("items")
    _require(
        isinstance(items, list) and len(items) > 0,
        f"{where}: expected a non-empty items array (is the stack seeded?)",
    )
    return items


def _string_field(record: Any, field: str, where: str) -> str:
    _require(isinstance(record, dict), f"{where}: expected a JSON object")
    value = record.get(field)
    _require(
        isinstance(value, str) and value,
        f"{where}: expected a non-empty {field!r} string",
    )
    return value


def validate_blocks(payload: Any) -> None:
    for index, item in enumerate(_non_empty_items(payload, "GET /blocks")):
        where = f"GET /blocks item {index}"
        _require(
            isinstance(item.get("number"), int) if isinstance(item, dict) else False,
            f"{where}: expected an integer number",
        )
        _string_field(item, "hash", where)


def _detail_validator(
    label: str,
    container: str,
    field: str,
    expected: str,
) -> Callable[[Any], None]:
    """Check that ``payload[container][field]`` matches ``expected``."""
    wanted = expected.lower()

    def check(payload: Any) -> None:
        _require(isinstance(payload, dict), f"{label}: expected an object")
        record = payload.get(container)
        _require(
            isinstance(record, dict),
            f"{label}: expected a {container} object",
        )
        actual = _string_field(record, field, label)
        _require(
            actual.lower() == wanted,
            f"{label}: {field} mismatch {actual!r} != {expected!r}",
        )

    return check


def validate_transaction_detail(expected_hash: str) -> Callable[[Any], None]:
    return _detail_validator(
        "GET /transactions/{hash}", "transaction", "hash", expected_hash
    )


def validate_address_detail(expected_address: str) -> Callable[[Any], None]:
    return _detail_validator(
        "GET /addresses/{address}", "address", "address", expected_address
    )


def validate_token_detail(expected_address: str) -> Callable[[Any], None]:
    return _detail_validator(
        "GET /tokens/{address}", "token", "address", expected_address
    )


def validate_search(expected_hash: str) -> Callable[[Any], None]:
    label = "GET /search?q={hash}"

    def check(payload: Any) -> None:
        _require(isinstance(payload, dict), f"{label}: expected an object")
        kind = payload.get("kind")
        _require(
            kind == "transaction",
            f"{label}: expected kind 'transaction', got {kind!r}",
        )
        results = payload.get("results")
        _require(
            isinstance(results, list) and len(results) > 0,
            f"{label}: expected at least one result for {expected_hash}",
        )
        wanted = expected_hash.lower()
        for result in results:
            if (
                isinstance(result, dict)
                and isinstance(result.get("hash"), str)
                and result["hash"].lower() == wanted
            ):
                return
        raise GateError(f"{label}: no result matched hash {expected_hash}")

    return check


# --------------------------------------------------------------------------
# Discovery and workloads
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class Discovery:
    block_number: int
    tx_hash: str
    address: str
    token: str


def discover(transport: HttpTransport) -> Discovery:
    """Find seeded fixtures: one block, transaction, address and token."""

    blocks = _non_empty_items(
        transport.fetch("/blocks?limit=1")[0], "GET /blocks?limit=1"
    )
    block = blocks[0]
    block_number = block.get("number") if isinstance(block, dict) else None
    _require(
        isinstance(block_number, int),
        "GET /blocks?limit=1: expected an integer number",
    )
    _string_field(block, "hash", "GET /blocks?limit=1")

    txs = _non_empty_items(
        transport.fetch("/transactions?limit=1")[0], "GET /transactions?limit=1"
    )
    tx_hash = _string_field(txs[0], "hash", "GET /transactions?limit=1")
    address = _string_field(txs[0], "from", "GET /transactions?limit=1")

    tokens = _non_empty_items(
        transport.fetch("/tokens?limit=1")[0], "GET /tokens?limit=1"
    )
    token = _string_field(tokens[0], "address", "GET /tokens?limit=1")

    return Discovery(
        block_number=block_number,
        tx_hash=tx_hash,
        address=address,
        token=token,
    )


def build_workloads(
    discovery: Discovery,
    detail_budget_ms: float = DETAIL_BUDGET_MS,
    search_budget_ms: float = SEARCH_BUDGET_MS,
) -> List[Workload]:
    return [
        Workload(
            name="blocks",
            path="/blocks?limit=25",
            budget_ms=detail_budget_ms,
            validate=validate_blocks,
        ),
        Workload(
            name="transaction",
            path=f"/transactions/{discovery.tx_hash}",
            budget_ms=detail_budget_ms,
            validate=validate_transaction_detail(discovery.tx_hash),
        ),
        Workload(
            name="address",
            path=f"/addresses/{discovery.address}",
            budget_ms=detail_budget_ms,
            validate=validate_address_detail(discovery.address),
        ),
        Workload(
            name="token",
            path=f"/tokens/{discovery.token}",
            budget_ms=detail_budget_ms,
            validate=validate_token_detail(discovery.token),
        ),
        Workload(
            name="search",
            path=f"/search?q={urllib.parse.quote(discovery.tx_hash, safe='')}",
            budget_ms=search_budget_ms,
            validate=validate_search(discovery.tx_hash),
        ),
    ]


# --------------------------------------------------------------------------
# Running and reporting
# --------------------------------------------------------------------------


def _attempt(transport: HttpTransport, workload: Workload) -> Tuple[str, Optional[float], Optional[str]]:
    try:
        payload, latency_ms = transport.fetch(workload.path)
        workload.validate(payload)
    except Exception as exc:  # a failed request is a failed sample, not a crash
        return workload.name, None, str(exc) or exc.__class__.__name__
    return workload.name, latency_ms, None


def run_gate(
    transport: HttpTransport,
    workloads: Sequence[Workload],
    iterations: int = DEFAULT_ITERATIONS,
    concurrency: int = DEFAULT_CONCURRENCY,
) -> List[WorkloadResult]:
    """Run every workload ``iterations`` times with bounded concurrency."""

    if iterations < 1:
        raise ValueError("iterations must be at least 1")
    if concurrency < 1:
        raise ValueError("concurrency must be at least 1")

    latencies: Dict[str, List[float]] = {workload.name: [] for workload in workloads}
    failures: Dict[str, List[str]] = {workload.name: [] for workload in workloads}

    jobs = [workload for workload in workloads for _ in range(iterations)]
    with ThreadPoolExecutor(max_workers=concurrency) as pool:
        for name, latency_ms, error in pool.map(
            lambda workload: _attempt(transport, workload), jobs
        ):
            if error is None and latency_ms is not None:
                latencies[name].append(latency_ms)
            else:
                failures[name].append(error or "unknown failure")

    results: List[WorkloadResult] = []
    for workload in workloads:
        samples = sorted(latencies[workload.name])
        failed = failures[workload.name]
        reasons: List[str] = []

        if failed:
            reasons.append(
                f"{len(failed)} failed sample(s), first: {failed[0]}"
            )
        if len(samples) != iterations:
            reasons.append(
                f"expected {iterations} valid samples, got {len(samples)}"
            )

        p95_ms = percentile_95(samples) if samples else None
        if p95_ms is not None and p95_ms > workload.budget_ms:
            reasons.append(
                f"p95 {p95_ms:.1f} ms exceeds the "
                f"{_format_number(workload.budget_ms)} ms budget"
            )

        results.append(
            WorkloadResult(
                name=workload.name,
                path=workload.path,
                budget_ms=workload.budget_ms,
                samples=len(samples),
                failures=len(failed),
                p50_ms=nearest_rank(samples, 50.0) if samples else None,
                p95_ms=p95_ms,
                max_ms=samples[-1] if samples else None,
                reasons=tuple(reasons),
            )
        )

    return results


def _format_number(value: float) -> str:
    """Render a fractional override without dropping its meaning."""

    return f"{value:.6g}"


def _error_rate(results: Sequence[WorkloadResult]) -> Tuple[int, int, Optional[float]]:
    """Aggregate attempted, failed and failed/attempted across workloads."""

    attempted = sum(result.samples + result.failures for result in results)
    failed = sum(result.failures for result in results)
    rate = failed / attempted if attempted else None
    return attempted, failed, rate


def report_lines(
    base_url: str,
    results: Sequence[WorkloadResult],
    iterations: int,
    concurrency: int,
) -> List[str]:
    lines = [
        f"perf-gate: {base_url}{API_PREFIX}",
        f"iterations={iterations} per workload, concurrency={concurrency}, "
        "latency includes the complete HTTP body",
        "",
        f"{'workload':<12}{'samples':>8}{'failed':>8}{'p50 ms':>9}"
        f"{'p95 ms':>9}{'max ms':>9}{'budget ms':>11}  result",
    ]
    for result in results:
        def cell(value: Optional[float]) -> str:
            return "-" if value is None else f"{value:.2f}"

        lines.append(
            f"{result.name:<12}{result.samples:>8}{result.failures:>8}"
            f"{cell(result.p50_ms):>9}{cell(result.p95_ms):>9}"
            f"{cell(result.max_ms):>9}{_format_number(result.budget_ms):>11}"
            f"  {'pass' if result.passed else 'FAIL'}"
        )
        for reason in result.reasons:
            lines.append(f"  {result.name}: {reason}")

    passed = all(result.passed for result in results)
    attempted, failed, rate = _error_rate(results)
    rate_text = "n/a" if rate is None else f"{rate:.1%}"
    lines.append("")
    lines.append(
        f"overall: {'PASS' if passed else 'FAIL'} "
        f"(error rate {rate_text}: {failed}/{attempted} requests failed)"
    )
    return lines


def result_payload(
    base_url: str,
    results: Sequence[WorkloadResult],
    iterations: int,
    concurrency: int,
) -> Dict[str, Any]:
    attempted, failed, rate = _error_rate(results)
    return {
        "base_url": base_url,
        "api_prefix": API_PREFIX,
        "iterations": iterations,
        "concurrency": concurrency,
        "percentile": "nearest-rank p95, whole HTTP body in the window",
        "attempted": attempted,
        "failed": failed,
        "error_rate": rate,
        "overall": "pass" if all(result.passed for result in results) else "fail",
        "workloads": [
            {
                "name": result.name,
                "path": result.path,
                "samples": result.samples,
                "failures": result.failures,
                "attempted": result.samples + result.failures,
                "error_rate": (
                    result.failures / (result.samples + result.failures)
                    if result.samples + result.failures
                    else None
                ),
                "p50_ms": result.p50_ms,
                "p95_ms": result.p95_ms,
                "max_ms": result.max_ms,
                "budget_ms": result.budget_ms,
                "result": "pass" if result.passed else "fail",
                "reasons": list(result.reasons),
            }
            for result in results
        ],
    }


def normalize_base_url(raw: str) -> str:
    base = raw.strip().rstrip("/")
    parsed = urllib.parse.urlsplit(base)
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise ValueError(
            f"--base-url must be http(s)://host[:port], got {raw!r}"
        )
    if parsed.path not in ("", "/"):
        raise ValueError(
            f"--base-url must not carry a path; {API_PREFIX} is fixed, got {raw!r}"
        )
    if parsed.query or parsed.fragment:
        raise ValueError("--base-url must not carry a query or fragment")
    return base


def _positive_finite(value: float) -> bool:
    """Reject NaN and infinities, which compare false against ``<= 0``."""

    return math.isfinite(value) and value > 0.0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Time seeded read endpoints of the explorer API against fixed "
            "nearest-rank p95 budgets. Needs a stack with the fixture "
            "scenarios indexed; it never starts or seeds anything."
        )
    )
    parser.add_argument(
        "--base-url",
        default=DEFAULT_BASE_URL,
        help=f"backend origin, loopback only by default ({DEFAULT_BASE_URL})",
    )
    parser.add_argument(
        "--iterations",
        type=int,
        default=DEFAULT_ITERATIONS,
        help=f"exact valid samples per endpoint ({DEFAULT_ITERATIONS})",
    )
    parser.add_argument(
        "--concurrency",
        type=int,
        default=DEFAULT_CONCURRENCY,
        help=f"bounded parallel requests ({DEFAULT_CONCURRENCY})",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT_SECONDS,
        metavar="SECONDS",
        help=f"per-request timeout ({DEFAULT_TIMEOUT_SECONDS:.0f} s)",
    )
    parser.add_argument(
        "--detail-budget-ms",
        type=float,
        default=DETAIL_BUDGET_MS,
        help=f"p95 budget for blocks/details/search-free paths "
        f"({DETAIL_BUDGET_MS:.0f} ms)",
    )
    parser.add_argument(
        "--search-budget-ms",
        type=float,
        default=SEARCH_BUDGET_MS,
        help=f"p95 budget for /search ({SEARCH_BUDGET_MS:.0f} ms)",
    )
    parser.add_argument(
        "--json-out",
        default=None,
        help="also write the report as JSON to this path",
    )
    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    try:
        base_url = normalize_base_url(args.base_url)
    except ValueError as exc:
        parser.error(str(exc))
    if args.iterations < 1:
        parser.error("--iterations must be at least 1")
    if args.concurrency < 1:
        parser.error("--concurrency must be at least 1")
    if not _positive_finite(args.timeout):
        parser.error("--timeout must be a finite positive number")
    if not _positive_finite(args.detail_budget_ms):
        parser.error("--detail-budget-ms must be a finite positive number")
    if not _positive_finite(args.search_budget_ms):
        parser.error("--search-budget-ms must be a finite positive number")

    transport = HttpTransport(base_url, API_PREFIX, args.timeout)
    try:
        discovery = discover(transport)
        workloads = build_workloads(
            discovery,
            detail_budget_ms=args.detail_budget_ms,
            search_budget_ms=args.search_budget_ms,
        )
    except GateError as exc:
        print(f"perf-gate: discovery failed: {exc}", file=sys.stderr)
        return 1

    print(
        "perf-gate: discovered "
        f"block {discovery.block_number}, tx {discovery.tx_hash}, "
        f"address {discovery.address}, token {discovery.token}",
        flush=True,
    )

    results = run_gate(
        transport,
        workloads,
        iterations=args.iterations,
        concurrency=args.concurrency,
    )
    for line in report_lines(base_url, results, args.iterations, args.concurrency):
        print(line, flush=True)

    if args.json_out:
        payload = result_payload(
            base_url, results, args.iterations, args.concurrency
        )
        try:
            with open(args.json_out, "w", encoding="utf-8") as handle:
                json.dump(payload, handle, indent=2, sort_keys=True)
                handle.write("\n")
        except OSError as exc:
            print(f"perf-gate: cannot write {args.json_out}: {exc}", file=sys.stderr)
            return 1

    return 0 if all(result.passed for result in results) else 1


if __name__ == "__main__":
    sys.exit(main())
