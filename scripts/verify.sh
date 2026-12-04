#!/usr/bin/env bash
# Runs the full verification sequence and writes evidence into .runtime/.
# Everything runs in Docker; the host needs only bash and docker.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
OUT="$ROOT/.runtime"
mkdir -p "$OUT"

step() { printf '\n== %s\n' "$1" | tee -a "$OUT/verify.log"; }

step "compose config (local, external, test)"
docker compose config --quiet
docker compose -f docker-compose.external.yml config --quiet
docker compose -f docker-compose.test.yml -p evm-explorer-test config --quiet

step "unit tests (cargo test --workspace)"
docker run --rm -v "$ROOT":/src -w /src evm-explorer/rust:test \
  cargo test --workspace --locked 2>&1 | tee "$OUT/cargo-test.log" | tail -20

step "artifacts present"
make artifacts-check

step "start the isolated test stack"
docker compose -f docker-compose.test.yml -p evm-explorer-test up --build -d 2>&1 | tail -5
docker compose -f docker-compose.test.yml -p evm-explorer-test ps

step "wait for readiness"
for i in $(seq 1 60); do
  if curl -fsS http://127.0.0.1:8081/health/ready >/dev/null 2>&1 \
     && curl -fsS http://127.0.0.1:3001/health >/dev/null 2>&1; then
    break
  fi
  sleep 2
done
curl -fsS http://127.0.0.1:8081/api/v1/status | tee "$OUT/status-before-fixtures.json" | head -c 400
echo

step "fixtures: deploy and run every scenario"
docker compose -f docker-compose.test.yml -p evm-explorer-test run --rm \
  fixtures scenario --manifest /manifest/fixtures.json 2>&1 | tail -20
test -s "$OUT/fixtures.json"

step "wait for the indexer to catch up"
for i in $(seq 1 120); do
  synced=$(curl -fsS http://127.0.0.1:8081/api/v1/status \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["indexed"]["synced"])' 2>/dev/null || echo False)
  if [ "$synced" = "True" ]; then break; fi
  sleep 2
done

step "integration checks"
docker compose -f docker-compose.test.yml -p evm-explorer-test run --rm \
  -e ALLOW_CHAIN_MUTATION=1 -e ITEST_OUTPUT=/manifest/itest.json \
  -v "$OUT":/manifest --entrypoint /usr/local/bin/explorer-itest fixtures \
  2>&1 | tee "$OUT/itest.log"

step "API snapshots (real data)"
for path in status blocks transactions tokens contracts logs "search?q=0x1"; do
  name=$(echo "$path" | tr '/?=&' '_')
  curl -fsS "http://127.0.0.1:8081/api/v1/$path" > "$OUT/api-$name.json"
done

step "stress load"
docker compose -f docker-compose.test.yml -p evm-explorer-test run --rm \
  fixtures stress --manifest /manifest/stress.json 2>&1 | tail -5

step "benchmarks (read path)"
docker compose -f docker-compose.test.yml -p evm-explorer-test run --rm \
  --entrypoint /usr/local/bin/explorer-bench \
  -e BENCH_API_URL=http://backend:8080 fixtures read --iterations 200 --concurrency 50 \
  2>&1 | tee "$OUT/bench-read.json" | tail -5

step "benchmarks (synthetic write, clearly labelled)"
docker compose -f docker-compose.test.yml -p evm-explorer-test run --rm \
  --entrypoint /usr/local/bin/explorer-bench fixtures write \
  --blocks 1000 --txs-per-block 100 --logs-per-tx 1 \
  2>&1 | tee "$OUT/bench-write.json" | tail -5

step "frontend build and end-to-end"
( cd web && E2E_BASE_URL=http://127.0.0.1:3001 npm run test:e2e ) 2>&1 | tee "$OUT/e2e.log" | tail -20

step "restart resilience"
docker compose -f docker-compose.test.yml -p evm-explorer-test restart backend indexer
sleep 20
curl -fsS http://127.0.0.1:8081/api/v1/status > "$OUT/status-after-restart.json"

echo
echo "evidence written to $OUT"
