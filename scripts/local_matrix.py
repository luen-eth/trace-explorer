#!/usr/bin/env python3
"""Run Ganache/PoS checks in newly named stacks, using existing images only.

Never builds, pulls images, starts a Docker daemon, or reuses an existing
Compose project. Runtime output stays under the ignored .runtime directory.
"""
from __future__ import annotations

import argparse
import json
import os
import secrets
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid

from indexer_lag import measure
from configure_local import database_url
from node_probe import JsonClient, ProbeError, identity

ROOT = Path(__file__).resolve().parent.parent
PROFILES = {
    "ganache": {"compose": "docker-compose.test.yml", "node": "ganache", "rpc_port": 7545,
                "image": "test", "manifest": "fixtures.json"},
    "pos": {"compose": "docker-compose.pos.yml", "node": "anvil", "rpc_port": 8545,
            "image": "pos", "manifest": "pos.json"},
}


class Runner:
    def __call__(self, command, *, env, capture=False, cwd=ROOT):
        result = subprocess.run(command, cwd=cwd, env=env, text=True,
                                stdout=subprocess.PIPE if capture else None, check=True)
        return result.stdout.strip() if capture else ""


def compose_command(profile, project):
    return ["docker", "compose", "--env-file", os.devnull,
            "-f", PROFILES[profile]["compose"], "-p", project]


def tool_command(base, tool, *arguments, extra=()):
    return [*base, "run", "--rm", "--no-deps", "--no-build", "--pull", "never",
            *extra, tool, *arguments]


def loopback_endpoint(binding):
    # Compose port uses the explicitly loopback-bound publication, never a URL
    # supplied by an RPC response.
    host, separator, port = binding.strip().rpartition(":")
    if separator != ":" or host != "127.0.0.1" or not port.isdigit() or not 0 < int(port) < 65536:
        raise ProbeError("Compose did not publish a single loopback endpoint")
    return "http://127.0.0.1:" + port


def run_profile(profile, stage, *, runner=None, client=None, output_root=None):
    runner = runner or Runner()
    client = client or JsonClient()
    spec = PROFILES[profile]
    project = f"trace-check-{profile}-{uuid.uuid4().hex[:12]}"
    output_root = Path(output_root or ROOT / ".runtime" / "checks")
    output_root.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix=project + "-", dir=output_root))
    password = secrets.token_urlsafe(24)
    env = {**os.environ, "IMAGE_TAG": spec["image"], "FIXTURE_OUTPUT_DIR": str(output),
           "POSTGRES_USER": "explorer", "POSTGRES_DB": "explorer", "POSTGRES_PASSWORD": password,
           "DATABASE_URL": database_url(password),
           "TEST_POSTGRES_PORT": "0", "TEST_GANACHE_PORT": "0", "TEST_API_PORT": "0",
           "TEST_FRONTEND_PORT": "0", "POS_RPC_PORT": "0", "POS_API_PORT": "0",
           "POS_FRONTEND_PORT": "0", "EXPLORER_CHAINS": "", "BEACON_API_URL": ""}
    base = compose_command(profile, project)
    report = {"profile": profile, "project": project, "passed": False, "stages": [],
              "application_images": {"rust": f"evm-explorer/rust:{spec['image']}",
                                     "web": f"evm-explorer/web:{spec['image']}"}}
    owned = False
    try:
        # Name uniqueness is checked before ownership. Never clean a collision,
        # including an orphan volume left by a different process.
        label = f"label=com.docker.compose.project={project}"
        for resource, args in [("container", ["ps", "-aq"]),
                               ("volume", ["volume", "ls", "-q"]),
                               ("network", ["network", "ls", "-q"])]:
            if runner(["docker", *args, "--filter", label], env=env, capture=True):
                raise ProbeError(f"generated project name already owns a {resource}; refusing reuse")
        # Record exactly which prebuilt images will be tested. The source tree
        # is not compiled or silently substituted for these image contents.
        for name, image in report["application_images"].items():
            report[name + "_image_id"] = runner(
                ["docker", "image", "inspect", "--format", "{{.Id}}", image], env=env, capture=True)
        owned = True
        (output / "owner.json").write_text(json.dumps({"project": project, "profile": profile}))
        runner([*base, "up", "--no-build", "--pull", "never", "--wait", "--wait-timeout", "120",
                "postgres", spec["node"], "migrate", "backend", "indexer", "frontend"], env=env)
        api = loopback_endpoint(runner([*base, "port", "backend", "8080"], env=env, capture=True))
        web = loopback_endpoint(runner([*base, "port", "frontend", "3000"], env=env, capture=True))
        rpc = loopback_endpoint(runner([*base, "port", spec["node"], str(spec["rpc_port"])],
                                       env=env, capture=True))
        manifest = "/manifest/" + spec["manifest"]
        runner(tool_command(base, "fixtures", "scenario", "--manifest", manifest), env=env)
        report["chain"] = identity(client, rpc, api)
        # Wait for seeded records before browser checks. An empty/error page
        # never qualifies as a successfully audited explorer.
        deadline = time.monotonic() + 90
        while True:
            status = client.api(api, "/status")
            totals = status.get("stats", {})
            if all(isinstance(totals.get(key), int) and totals[key] > 0
                   for key in ("transactions", "tokens", "contracts")) and status.get("indexed", {}).get("lag", 999) <= 2:
                break
            if time.monotonic() >= deadline:
                raise ProbeError("fixture records did not become visible before the timeout")
            time.sleep(0.25)
        report["capabilities"] = [{key: item.get(key) for key in ("method", "variant", "status")}
                                  for item in status.get("capabilities", {}).get("items", [])]
        if not report["capabilities"]:
            raise ProbeError("node capability matrix is empty")
        if stage in {"all", "itest"}:
            runner(tool_command(base, "fixtures", extra=(
                "-e", "ALLOW_CHAIN_MUTATION=1", "-e", "FIXTURE_MANIFEST=" + manifest,
                "-e", "ITEST_OUTPUT=/manifest/itest.json",
                "--entrypoint", "/usr/local/bin/explorer-itest")), env=env)
            report["stages"].append("integration")
        browser_env = {**env, "E2E_BASE_URL": web, "E2E_REQUIRE_DATA": "1", "CI": ""}
        if stage in {"all", "e2e"}:
            runner(["npm", "run", "test:e2e"], env=browser_env, cwd=ROOT / "web")
            runner(["npm", "run", "test:a11y"], env=browser_env, cwd=ROOT / "web")
            report["stages"].extend(["e2e", "axe-light-dark"])
        if stage == "all":
            lag = measure(client, rpc, api)
            (output / "indexer-lag.json").write_text(json.dumps(lag, indent=2) + "\n")
            if not lag["passed"]:
                raise ProbeError("indexer lag p95 exceeded three seconds")
            runner([sys.executable, "scripts/perf_gate.py", "--base-url", api], env=env)
            runner(["npm", "run", "test:perf"], env={**browser_env, "PERF_BASE_URL": web}, cwd=ROOT / "web")
            report["stages"].extend(["indexer-lag", "api-p95", "browser-lcp-cls"])
        report["passed"] = True
    except Exception as error:
        report["failure"] = str(error) if isinstance(error, ProbeError) else type(error).__name__
        raise
    finally:
        # Only this process's newly-created project may be removed. Existing
        # named development and test stacks are never used by this runner.
        if owned:
            try:
                runner([*base, "down", "--volumes", "--remove-orphans"], env=env)
                report["cleanup"] = "removed owned disposable resources"
            except Exception:
                report["passed"] = False
                report["cleanup"] = "failed; inspect only the project named in this report"
                raise
            finally:
                (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        else:
            (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(f"{profile} evidence: {output / 'report.json'}")
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=[*PROFILES, "all"], default="all")
    parser.add_argument("--stage", choices=["all", "itest", "e2e"], default="all")
    args = parser.parse_args(argv)
    profiles = list(PROFILES) if args.profile == "all" else [args.profile]
    failed = False
    for profile in profiles:
        try:
            run_profile(profile, args.stage)
        except (OSError, subprocess.CalledProcessError, ProbeError) as error:
            # Avoid printing the inherited environment or authenticated URLs.
            print(f"{profile}: failed ({type(error).__name__}); inspect its local report", file=sys.stderr)
            failed = True
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
