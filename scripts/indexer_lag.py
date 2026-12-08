#!/usr/bin/env python3
"""Measure new canonical blocks from node observation to explorer visibility.

No mining, seeds, builds or service changes. Seconds are monotonic observation
latency, not a difference between block timestamps. Blocks known to have been
indexed before the node probe are excluded. A hash replacement fails the run.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import sys
import time

from node_probe import JsonClient, ProbeError, block_hash, endpoint, identity, positive, quantity
from perf_gate import percentile_95


def measure(client, rpc_url, api_url, *, samples=20, budget=3.0, poll=0.1,
            timeout=10.0, duration=120.0, clock=time.monotonic, sleep=time.sleep):
    if samples < 1 or samples > 1000:
        raise ProbeError("samples must be in [1, 1000]")
    for value in (budget, poll, timeout, duration):
        positive(str(value))
    chain = identity(client, rpc_url, api_url)
    initial = client.rpc(rpc_url, "eth_getBlockByNumber", ["latest", False])
    last_number = quantity(initial.get("number"))
    pending = {}
    observations = []
    already_indexed = 0
    deadline = clock() + duration
    while len(observations) < samples:
        if clock() >= deadline:
            raise ProbeError(f"measurement timed out: {len(observations)}/{samples} fresh samples")
        status = client.api(api_url, "/status")
        current_chain = status.get("chain", {})
        if any(current_chain.get(key) != value for key, value in chain.items()):
            raise ProbeError("explorer chain identity changed during measurement")
        indexed = status.get("indexed", {}).get("number")
        if not isinstance(indexed, int) or isinstance(indexed, bool) or indexed < 0:
            raise ProbeError("explorer did not report an indexed height")
        started = clock()
        head = client.rpc(rpc_url, "eth_getBlockByNumber", ["latest", False])
        number = quantity(head.get("number"))
        hash_ = block_hash(head.get("hash"))
        if number < last_number:
            raise ProbeError("node head moved backwards during measurement")
        if number > last_number:
            last_number = number
            if number <= indexed:
                already_indexed += 1
            elif len(observations) + len(pending) < samples:
                pending[hash_] = (number, started)
        for expected_hash, (height, start) in list(pending.items()):
            result = client.api(api_url, "/blocks/" + expected_hash, missing_ok=True)
            observed = clock()
            if observed - start > timeout:
                raise ProbeError(f"block {height}: indexer visibility timeout")
            if result is None:
                continue
            block = result.get("block", {})
            if (block.get("number") != height or block.get("canonical") is not True
                    or block_hash(block.get("hash")) != expected_hash):
                raise ProbeError(f"block {height}: explorer returned a different or noncanonical block")
            canonical = client.rpc(rpc_url, "eth_getBlockByNumber", [hex(height), False])
            if not isinstance(canonical, dict) or block_hash(canonical.get("hash")) != expected_hash:
                raise ProbeError(f"block {height}: canonical hash changed during measurement")
            observations.append({"number": height, "hash": expected_hash, "seconds": observed - start})
            del pending[expected_hash]
        if len(observations) < samples:
            sleep(poll)
    p95 = percentile_95([sample["seconds"] for sample in observations])
    return {"chain": chain, "metric": "node-observed-to-indexed-canonical-block",
            "percentile_method": "nearest-rank", "poll_seconds": poll,
            "samples": observations, "excluded_already_indexed": already_indexed,
            "p95_seconds": p95, "budget_seconds": budget, "passed": p95 <= budget}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rpc-url", default=os.environ.get("RPC_HTTP_URL"))
    parser.add_argument("--api-url", default=os.environ.get("API_URL", "http://127.0.0.1:8081"))
    parser.add_argument("--samples", type=int, default=20)
    parser.add_argument("--budget-seconds", type=positive, default=3.0)
    parser.add_argument("--poll-seconds", type=positive, default=0.1)
    parser.add_argument("--timeout-seconds", type=positive, default=10.0)
    parser.add_argument("--duration-seconds", type=positive, default=120.0)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    try:
        if not args.rpc_url:
            raise ProbeError("set RPC_HTTP_URL or --rpc-url")
        report = measure(JsonClient(), endpoint(args.rpc_url), endpoint(args.api_url),
                         samples=args.samples, budget=args.budget_seconds, poll=args.poll_seconds,
                         timeout=args.timeout_seconds, duration=args.duration_seconds)
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
        return 0 if report["passed"] else 1
    except (ProbeError, ValueError, TypeError, AttributeError) as error:
        print(f"Indexer lag gate failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
