# Runtime stacks use Docker. Local gates use Python/Node without compiling the app.
SHELL := /bin/bash
COMPOSE := docker compose
TEST_COMPOSE := docker compose -f docker-compose.test.yml -p evm-explorer-test
RUST_IMAGE := evm-explorer/rust:dev
TEST_IMAGE := evm-explorer/rust:test
CARGO_RUN = docker run --rm -v $(PWD):/src -w /src $(RUST_IMAGE) /usr/local/bin/explorer-api

.PHONY: help up down ps logs restart frontend-logs indexer-logs api-logs \
        config-check config-check-external config-check-test \
        artifacts artifacts-check \
        test unit-check clippy fmt \
        up-test down-test fixtures scenario itest stress e2e bench clean-images \
        perf-gate perf-gate-unit \
        verify verify-pos

.PHONY: test-local test-matrix itest-pos e2e-pos a11y indexer-lag configure-local

configure-local:
	python3 scripts/configure_local.py

# These targets never build or pull images. Each matrix run uses a newly named
# disposable project and fails clearly when prebuilt application images lack.
test-local:
	python3 -m unittest discover -s scripts -p 'test_*.py' -v
	cd web && npm run test:unit

test-matrix:
	python3 scripts/local_matrix.py

itest-pos:
	python3 scripts/local_matrix.py --profile pos --stage itest

e2e-pos:
	python3 scripts/local_matrix.py --profile pos --stage e2e

a11y:
	cd web && npm run test:a11y

indexer-lag:
	python3 scripts/indexer_lag.py $(ARGS)

help:
	@echo "make configure-local  create private .env for a new database; preserves existing files"
	@echo "make up             start the whole stack (docker compose up --build -d)"
	@echo "make down           stop the stack, keep volumes"
	@echo "make logs           follow all logs"
	@echo "make ps             service status"
	@echo "make config-check   validate docker-compose.yml"
	@echo "make config-check-external  validate docker-compose.external.yml"
	@echo "make config-check-test      validate docker-compose.test.yml"
	@echo "make artifacts      recompile the Solidity fixtures with the pinned solc image"
	@echo "make test           cargo test inside the Rust image"
	@echo "make up-test        start the isolated test stack"
	@echo "make fixtures       deploy fixtures and run every scenario on the test chain"
	@echo "make verify         match committed verification records against on-chain bytecode"
	@echo "make stress         generate extra load on the test chain"
	@echo "make itest          run the integration checks against the test stack"
	@echo "make cleanup        orphan retention dry run (ARGS=--apply deletes)"
	@echo "make e2e            Playwright against the test frontend"
	@echo "make perf-gate       opt-in read-path and browser budgets (API_URL, WEB_URL)"
	@echo "make perf-gate-unit  unit tests for scripts/perf_gate.py"
	@echo "make bench          run the repeatable benchmarks"

up:
	$(COMPOSE) up --build -d
	@echo "frontend: http://localhost:$${FRONTEND_PORT:-3000}"
	@echo "api:      http://localhost:$${API_PORT:-8080}/api/v1/status"

down:
	$(COMPOSE) down

ps:
	$(COMPOSE) ps

logs:
	$(COMPOSE) logs -f --tail=100

frontend-logs:
	$(COMPOSE) logs -f --tail=100 frontend

indexer-logs:
	$(COMPOSE) logs -f --tail=100 indexer

api-logs:
	$(COMPOSE) logs -f --tail=100 backend

restart:
	$(COMPOSE) restart backend indexer frontend

config-check:
	$(COMPOSE) config --quiet && echo "docker-compose.yml is valid"

config-check-external:
	$(COMPOSE) -f docker-compose.external.yml config --quiet && echo "docker-compose.external.yml is valid"

config-check-test:
	$(COMPOSE) -f docker-compose.test.yml -p evm-explorer-test config --quiet && echo "docker-compose.test.yml is valid"

# The Solidity compiler runs in Docker; the artifacts are committed so the
# fixture image never needs solc at runtime.
artifacts:
	docker run --rm \
		-v $(PWD)/fixtures/contracts:/src:ro \
		-v $(PWD)/fixtures/artifacts:/out \
		ethereum/solc:0.8.28 \
		--evm-version paris --optimize --optimize-runs 200 \
		--abi --bin --bin-runtime --metadata-hash none \
		-o /out --overwrite \
		/src/FixtureErc20.sol /src/FixtureErc721.sol /src/FixtureErc1155.sol \
		/src/FixtureVault.sol /src/FixtureFactory.sol /src/FixtureNested.sol \
		/src/FixtureErc2309.sol /src/FixtureProxy.sol /src/Fixture4337.sol

artifacts-check:
	@for f in FixtureErc20 FixtureErc721 FixtureErc1155 FixtureVault FixtureFactory FixtureNested FixtureErc2309; do \
		test -s fixtures/artifacts/$$f.abi || { echo "missing $$f.abi"; exit 1; }; \
		test -s fixtures/artifacts/$$f.bin || { echo "missing $$f.bin"; exit 1; }; \
		test -s fixtures/artifacts/$$f.bin-runtime || { echo "missing $$f.bin-runtime"; exit 1; }; \
	done
	@echo "fixture artifacts present"

fmt:
	docker run --rm -v $(PWD):/src -w /src $(RUST_IMAGE) cargo fmt --all -- --check

clippy:
	docker run --rm -v $(PWD):/src -w /src $(RUST_IMAGE) cargo clippy --workspace --all-targets -- -D warnings

test:
	docker run --rm -v $(PWD):/src -w /src $(RUST_IMAGE) cargo test --workspace --locked

unit-check: fmt clippy test

up-test:
	$(TEST_COMPOSE) up --build -d
	@echo "test frontend: http://localhost:$${TEST_FRONTEND_PORT:-3001}"
	@echo "test api:      http://localhost:$${TEST_API_PORT:-8081}/api/v1/status"

down-test:
	$(TEST_COMPOSE) down

fixtures:
	$(TEST_COMPOSE) run --rm fixtures scenario --manifest /manifest/fixtures.json

verify:
	$(TEST_COMPOSE) run --rm verify --verifications /verifications --manifest /manifest/fixtures.json

verify-pos:
	docker compose -f docker-compose.pos.yml -p ethereum-pos-explorer run --rm verify --verifications /verifications --manifest /manifest/pos.json

itest:
	python3 scripts/local_matrix.py --profile ganache --stage itest

cleanup:
	$(TEST_COMPOSE) run --rm \
		--entrypoint /usr/local/bin/explorer-cleanup \
		cleanup $(ARGS)

scenario: fixtures

stress:
	$(TEST_COMPOSE) run --rm fixtures stress --manifest /manifest/stress.json

e2e:
	cd web && E2E_BASE_URL=http://localhost:$${TEST_FRONTEND_PORT:-3001} npm run test:e2e

# Opt-in gate against a stack that is already running and seeded. It starts,
# seeds and mutates nothing: the Python gate measures the HTTP read paths, then
# Playwright measures the production frontend with Chromium. Override the
# targets with API_URL / WEB_URL.
perf-gate:
	@API_URL="$${API_URL:-http://127.0.0.1:$${TEST_API_PORT:-8081}}" ; \
	WEB_URL="$${WEB_URL:-http://localhost:$${TEST_FRONTEND_PORT:-3001}}" ; \
	echo "perf-gate api: $$API_URL" ; \
	echo "perf-gate web: $$WEB_URL" ; \
	python3 scripts/perf_gate.py --base-url "$$API_URL" && \
	cd web && PERF_E2E=1 PERF_BASE_URL="$$WEB_URL" npm run test:perf

perf-gate-unit:
	python3 -m unittest discover -s scripts -p "test_*.py" -v

bench:
	$(TEST_COMPOSE) run --rm --no-deps --no-build --pull never \
		--entrypoint /usr/local/bin/explorer-bench fixtures

clean-images:
	-docker image rm $(RUST_IMAGE) $(TEST_IMAGE) evm-explorer/web:dev evm-explorer/web:test
