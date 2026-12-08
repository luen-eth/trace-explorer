#!/usr/bin/env python3
"""Bounded archive readiness, exact coverage and checkpoint-resume checks.

Credentials come from MAINNET_RPC_URL / DATABASE_URL and are never reported.
These commands do not start a backfill or restart any existing service.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from node_probe import JsonClient, ProbeError, block_hash, endpoint, quantity

# go-ethereum v1.17.11 params/config.go, MainnetGenesisHash.
MAINNET_GENESIS = "0xd4e56740f876aef8c010b86a40d5f56745a118d0906a34e69aec8c0db1cb8fa3"


def probe_archive(client, rpc_url, height=99998, require_traces=False):
    started = time.monotonic()
    chain_id = quantity(client.rpc(rpc_url, "eth_chainId", []))
    if chain_id != 1:
        raise ProbeError("the archive readiness check requires Ethereum mainnet")
    genesis = client.rpc(rpc_url, "eth_getBlockByNumber", ["0x0", False])
    genesis_hash = block_hash(genesis.get("hash"))
    if genesis_hash != MAINNET_GENESIS:
        raise ProbeError("chain ID 1 has a different genesis; this is not Ethereum mainnet")
    block = client.rpc(rpc_url, "eth_getBlockByNumber", [hex(height), True])
    if not isinstance(block, dict) or quantity(block.get("number")) != height:
        raise ProbeError("historical block is missing or has the wrong height")
    expected_hash = block_hash(block.get("hash"))
    txs = block.get("transactions")
    if not isinstance(txs, list) or not txs or not isinstance(txs[0], dict):
        raise ProbeError("choose an old block with transactions to check historical receipts and tracing")
    checked = 0
    receipt_logs = []
    for tx in txs[:3]:
        tx_hash = block_hash(tx.get("hash"))
        receipt = client.rpc(rpc_url, "eth_getTransactionReceipt", [tx_hash])
        if (not isinstance(receipt, dict) or block_hash(receipt.get("blockHash")) != expected_hash
                or block_hash(receipt.get("transactionHash")) != tx_hash):
            raise ProbeError("a historical receipt is missing or does not match its block/transaction")
        logs = receipt.get("logs")
        if not isinstance(logs, list):
            raise ProbeError("historical receipt logs are missing")
        receipt_logs.extend(logs)
        checked += 1
    logs = client.rpc(rpc_url, "eth_getLogs", [{"fromBlock": hex(height), "toBlock": hex(height)}])
    if not isinstance(logs, list):
        raise ProbeError("historical eth_getLogs did not return an array")
    for log in logs:
        if block_hash(log.get("blockHash")) != expected_hash:
            raise ProbeError("historical logs refer to a different block")
    keys = {(log.get("transactionHash"), log.get("logIndex")) for log in logs}
    if any((log.get("transactionHash"), log.get("logIndex")) not in keys for log in receipt_logs):
        raise ProbeError("historical log query omitted a sampled receipt log")
    quantity(client.rpc(rpc_url, "eth_getBalance", [txs[0].get("from"), hex(height)]))
    traces = False
    try:
        trace = client.rpc(rpc_url, "debug_traceTransaction", [txs[0]["hash"], {"tracer": "callTracer", "timeout": "5s"}])
        traces = isinstance(trace, dict) and ("type" in trace or isinstance(trace.get("structLogs"), list))
    except ProbeError:
        pass
    if require_traces and not traces:
        raise ProbeError("archive execution tracing is unavailable")
    return {"chain_id": chain_id, "genesis_hash": genesis_hash, "sample_block": height,
            "block_hash": expected_hash, "sampled_receipts": checked, "historical_logs": True,
            "historical_state": True, "historical_tracing": traces,
            "elapsed_seconds": time.monotonic() - started,
            "scope": "bounded readiness probe; not proof of complete mainnet history", "passed": True}


def snapshot(client, api_url, audit_file):
    status = client.api(api_url, "/status")
    chain = status.get("chain", {})
    if not isinstance(chain.get("chain_id"), int) or not isinstance(chain.get("instance_id"), int):
        raise ProbeError("explorer chain identity is incomplete")
    block_hash(chain.get("genesis_hash"))
    indexed = status.get("indexed", {})
    number = indexed.get("number")
    if not isinstance(number, int) or isinstance(number, bool) or number < 0:
        raise ProbeError("no durable checkpoint is reported")
    hash_ = block_hash(indexed.get("hash"))
    block = client.api(api_url, "/blocks/" + hash_).get("block", {})
    if block.get("number") != number or block.get("canonical") is not True or block_hash(block.get("hash")) != hash_:
        raise ProbeError("checkpoint does not refer to an indexed canonical block")
    content = Path(audit_file).read_bytes()
    if content and not content.endswith(b"\n"):
        raise ProbeError("audit journal has a partial write; stop the isolated indexer before snapshotting")
    return {"chain": {key: chain.get(key) for key in ("chain_id", "genesis_hash", "instance_id")},
            "checkpoint": {"number": number, "hash": hash_},
            "audit_bytes": len(content), "audit_prefix_sha256": hashlib.sha256(content).hexdigest()}


def verify_resume(before, after, journal):
    if before["chain"] != after["chain"]:
        raise ProbeError("chain or indexer instance changed across restart")
    checkpoint = before["checkpoint"]["number"]
    if after["checkpoint"]["number"] <= checkpoint:
        raise ProbeError("no durable checkpoint progress after restart")
    offset = before["audit_bytes"]
    if hashlib.sha256(journal[:offset]).hexdigest() != before["audit_prefix_sha256"]:
        raise ProbeError("RPC journal prefix does not match the pre-restart snapshot")
    if journal and not journal.endswith(b"\n"):
        raise ProbeError("RPC journal has a partial write")
    records = [json.loads(line) for line in journal[offset:].splitlines() if line.strip()]
    reads = [row for row in records if row.get("full_block") is True]
    if not reads or any(not isinstance(row.get("number"), int) for row in reads):
        raise ProbeError("no complete auditable block-body requests after restart")
    numbers = [row["number"] for row in reads]
    if any(number <= checkpoint for number in numbers):
        raise ProbeError("a committed block body was requested again after restart")
    if min(numbers) != checkpoint + 1:
        raise ProbeError("restart did not resume at the next uncommitted block")
    if not any(row.get("ok") is True and row["number"] <= after["checkpoint"]["number"] for row in reads):
        raise ProbeError("no successful body request is covered by the new durable checkpoint")
    return {"passed": True, "chain": before["chain"], "before": before["checkpoint"],
            "after": after["checkpoint"], "first_body_height": min(numbers),
            "full_block_requests": len(reads), "committed_body_refetches": 0,
            "note": "Header-only canonicality checks are permitted; journal covers this bounded restart."}


def coverage_report(instance_id, start, end):
    if not 0 <= start <= end < 2**63 - 1 or not 0 < instance_id < 2**63 - 1:
        raise ProbeError("invalid instance or coverage range")
    if not os.environ.get("DATABASE_URL"):
        raise ProbeError("set DATABASE_URL for a read-only coverage snapshot")
    ranges = Path(__file__).with_name("coverage_ranges.sql").read_text().rstrip().rstrip(";")
    sql = """BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL statement_timeout = '60s';
SELECT jsonb_build_object('chain_id', chain_id, 'label', label, 'instance_id', id,
    'genesis_hash', '0x' || encode(genesis_hash, 'hex'), 'observed_at', transaction_timestamp())
FROM chain_instances WHERE id = :instance_id;
""" + "SELECT COALESCE(jsonb_agg(ranges), '[]'::jsonb) FROM (" + ranges + ") AS ranges;\nCOMMIT;\n"
    env = {**os.environ, "PGDATABASE": os.environ["DATABASE_URL"], "PGCONNECT_TIMEOUT": "5"}
    result = subprocess.run(["psql", "-X", "-A", "-t", "-q", "-v", "ON_ERROR_STOP=1",
                             "-v", f"instance_id={instance_id}", "-v", f"from_block={start}",
                             "-v", f"to_block={end}"], input=sql, text=True, capture_output=True, env=env)
    if result.returncode:
        raise ProbeError("read-only PostgreSQL coverage query failed")
    lines = result.stdout.strip().splitlines()
    if len(lines) != 2:
        raise ProbeError("coverage instance does not exist or returned an invalid snapshot")
    chain, rows = map(json.loads, lines)
    return {"chain": chain, "requested": {"from": start, "to": end}, "ranges": rows,
            "complete": bool(rows) and all(row["kind"] == "covered" for row in rows)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    probe = sub.add_parser("probe")
    probe.add_argument("--sample-block", type=int, default=99998)
    probe.add_argument("--require-traces", action="store_true")
    capture = sub.add_parser("snapshot")
    capture.add_argument("--audit-file", type=Path, required=True)
    resume = sub.add_parser("resume")
    resume.add_argument("--before", type=Path, required=True)
    resume.add_argument("--audit-file", type=Path, required=True)
    cover = sub.add_parser("coverage")
    cover.add_argument("--instance-id", type=int, required=True)
    cover.add_argument("--from-block", type=int, default=0)
    cover.add_argument("--to-block", type=int, required=True)
    for command in (probe, capture, resume, cover):
        command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        client = JsonClient()
        if args.command == "probe":
            if not os.environ.get("MAINNET_RPC_URL") or args.sample_block < 1:
                raise ProbeError("set MAINNET_RPC_URL and use a positive historical sample height")
            report = probe_archive(client, endpoint(os.environ["MAINNET_RPC_URL"]), args.sample_block, args.require_traces)
        elif args.command == "coverage":
            report = coverage_report(args.instance_id, args.from_block, args.to_block)
        else:
            api = endpoint(os.environ.get("API_URL", "http://127.0.0.1:8082"))
            report = snapshot(client, api, args.audit_file)
            if args.command == "resume":
                before = json.loads(args.before.read_text())
                old = client.api(api, "/blocks/" + before["checkpoint"]["hash"]).get("block", {})
                if old.get("canonical") is not True or old.get("number") != before["checkpoint"]["number"]:
                    raise ProbeError("the pre-restart checkpoint was replaced; retry on a stable chain")
                report = verify_resume(before, report, args.audit_file.read_bytes())
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
        return 1 if report.get("complete") is False else 0
    except (ProbeError, OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        message = str(error) if isinstance(error, ProbeError) else type(error).__name__
        print("Archive check failed: " + message, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
