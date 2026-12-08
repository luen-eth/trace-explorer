#!/usr/bin/env python3
"""Read-only RPC relay for a bounded checkpoint restart test.

The journal contains method names, block heights, and success flags, never the
upstream URL, credentials, transaction bodies or provider error messages.
Start it before the first indexing pass and keep its URL unchanged on restart.
"""
from __future__ import annotations

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import threading
import time

from node_probe import JsonClient, ProbeError, endpoint, quantity

READ_METHODS = {
    "eth_chainId", "net_version", "web3_clientVersion", "eth_blockNumber", "eth_syncing",
    "eth_getBlockByNumber", "eth_getBlockByHash", "eth_getBlockReceipts", "eth_getTransactionReceipt",
    "eth_getTransactionByHash", "eth_getBalance", "eth_getCode", "eth_getStorageAt", "eth_getLogs",
    "eth_call", "eth_estimateGas", "eth_feeHistory", "eth_gasPrice", "eth_maxPriorityFeePerGas",
    "eth_getProof", "eth_getTransactionCount", "eth_getUncleByBlockHashAndIndex",
    "debug_traceTransaction", "debug_traceBlockByNumber", "debug_traceBlockByHash",
    "trace_transaction", "trace_block", "trace_replayTransaction", "trace_filter", "txpool_status",
}


def summaries(request_body, response_body):
    requests = request_body if isinstance(request_body, list) else [request_body]
    responses = response_body if isinstance(response_body, list) else [response_body]
    by_id = {row.get("id"): row for row in responses if isinstance(row, dict)}
    output = []
    for request in requests:
        method = request.get("method")
        params = request.get("params", [])
        response = by_id.get(request.get("id"), {})
        result = response.get("result")
        full = method in {"eth_getBlockByNumber", "eth_getBlockByHash"} and len(params) > 1 and params[1] is True
        number = None
        if full:
            try:
                number = quantity(result.get("number")) if isinstance(result, dict) else None
                if method == "eth_getBlockByNumber" and isinstance(params[0], str) and params[0].startswith("0x"):
                    # A failed or mismatched response must not hide an old-body request.
                    number = quantity(params[0])
            except ProbeError:
                number = None
        output.append({"method": method, "full_block": full, "number": number,
                       "ok": response.get("error") is None and result is not None})
    return output


def handler_for(upstream, journal, client=None):
    client = client or JsonClient(timeout=30)
    lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_POST(self):
            body = None
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 0 < size <= 4 * 1024 * 1024:
                    raise ProbeError("invalid request size")
                body = json.loads(self.rfile.read(size))
                requests = body if isinstance(body, list) else [body]
                if not requests or any(not isinstance(row, dict) or row.get("method") not in READ_METHODS
                                       or not isinstance(row.get("params", []), list) for row in requests):
                    raise ProbeError("only read-only JSON-RPC methods are allowed")
                response = client.fetch(upstream, body)
                rows = summaries(body, response)
                with lock:
                    for row in rows:
                        journal.write(json.dumps({**row, "monotonic_seconds": time.monotonic()}) + "\n")
                    journal.flush()
                # Do not forward provider messages that could echo an authenticated URL.
                responses = response if isinstance(response, list) else [response]
                for row in responses:
                    if isinstance(row, dict) and row.get("error") is not None:
                        row["error"] = {"code": -32603, "message": "Upstream RPC rejected this read."}
                status = 200
            except (ProbeError, ValueError, TypeError, AttributeError, OSError):
                response = {"jsonrpc": "2.0", "id": None,
                            "error": {"code": -32603, "message": "RPC audit relay request failed."}}
                # A transport failure still records the attempted block fetch.
                if isinstance(body, (dict, list)):
                    try:
                        with lock:
                            for row in summaries(body, response):
                                if row["method"] in READ_METHODS:
                                    journal.write(json.dumps(row) + "\n")
                            journal.flush()
                    except (AttributeError, TypeError):
                        pass
                status = 502
            encoded = json.dumps(response).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(encoded)))
            self.end_headers()
            self.wfile.write(encoded)

    return Handler


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=18545)
    parser.add_argument("--listen-host", default="127.0.0.1")
    parser.add_argument("--journal", type=Path, required=True)
    args = parser.parse_args()
    if not os.environ.get("RPC_PROXY_UPSTREAM"):
        parser.error("set RPC_PROXY_UPSTREAM; it will not be printed")
    upstream = endpoint(os.environ["RPC_PROXY_UPSTREAM"])
    args.journal.parent.mkdir(parents=True, exist_ok=True)
    # An existing test journal is evidence; never truncate it.
    with args.journal.open("x") as journal:
        with ThreadingHTTPServer((args.listen_host, args.port), handler_for(upstream, journal)) as server:
            print(f"Read-only audit relay listening on port {server.server_port}", flush=True)
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass


if __name__ == "__main__":
    sys.exit(main())
