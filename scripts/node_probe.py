"""Small, credential-safe JSON clients shared by local verification commands."""
from __future__ import annotations

import json
import math
import re
import urllib.error
import urllib.parse
import urllib.request


class ProbeError(RuntimeError):
    pass


def positive(value: str) -> float:
    number = float(value)
    if not math.isfinite(number) or number <= 0:
        raise ValueError("expected a finite positive number")
    return number


def endpoint(value: str) -> str:
    url = urllib.parse.urlsplit(value)
    if url.scheme not in {"http", "https"} or not url.hostname or url.fragment:
        raise ProbeError("expected an HTTP(S) endpoint without a fragment")
    return value.rstrip("/")


def block_hash(value: object) -> str:
    if not isinstance(value, str) or not re.fullmatch(r"0x[0-9a-fA-F]{64}", value):
        raise ProbeError("invalid block hash")
    return value.lower()


def quantity(value: object) -> int:
    if not isinstance(value, str) or not re.fullmatch(r"0x[0-9a-fA-F]+", value):
        raise ProbeError("invalid RPC quantity")
    return int(value, 16)


class JsonClient:
    def __init__(self, timeout: float = 5.0):
        self.timeout = timeout

    def fetch(self, url: str, payload: dict | None = None, missing_ok: bool = False):
        data = None if payload is None else json.dumps(payload).encode()
        request = urllib.request.Request(url, data=data, headers={
            "Accept": "application/json", "Content-Type": "application/json",
        })
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                body = response.read(16 * 1024 * 1024 + 1)
            if len(body) > 16 * 1024 * 1024:
                raise ProbeError("JSON response exceeds the probe size limit")
            return json.loads(body)
        except urllib.error.HTTPError as error:
            if error.code == 404 and missing_ok:
                return None
            raise ProbeError(f"HTTP {error.code} from probe endpoint") from None
        except (urllib.error.URLError, OSError, TimeoutError, ValueError):
            # Exceptions can contain authenticated URLs or provider error text.
            raise ProbeError("probe endpoint unavailable or returned invalid JSON") from None

    def rpc(self, url: str, method: str, params: list):
        payload = self.fetch(url, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
        if not isinstance(payload, dict) or payload.get("id") != 1:
            raise ProbeError(f"{method}: invalid JSON-RPC response")
        if payload.get("error") is not None or "result" not in payload:
            raise ProbeError(f"{method}: RPC rejected the probe")
        return payload["result"]

    def api(self, url: str, path: str, missing_ok: bool = False):
        return self.fetch(url.rstrip("/") + "/api/v1" + path, missing_ok=missing_ok)


def identity(client: JsonClient, rpc_url: str, api_url: str) -> dict:
    chain_id = quantity(client.rpc(rpc_url, "eth_chainId", []))
    genesis = client.rpc(rpc_url, "eth_getBlockByNumber", ["0x0", False])
    if not isinstance(genesis, dict):
        raise ProbeError("RPC genesis is missing")
    genesis_hash = block_hash(genesis.get("hash"))
    status = client.api(api_url, "/status")
    chain = status.get("chain", {}) if isinstance(status, dict) else {}
    if chain.get("chain_id") != chain_id or block_hash(chain.get("genesis_hash")) != genesis_hash:
        raise ProbeError("RPC and explorer chain identity differ")
    return {"chain_id": chain_id, "genesis_hash": genesis_hash, "instance_id": chain.get("instance_id")}
