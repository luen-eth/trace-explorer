# Multi-stage build for the Rust services. The same image carries the API,
# indexer, migration runner and fixture tool; compose selects the command.
FROM rust:1.99.1-trixie AS builder

WORKDIR /src

# Dependency layer: copy only manifests first so that a source change does not
# invalidate the dependency build.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates/core/Cargo.toml crates/core/Cargo.toml
COPY crates/api/Cargo.toml crates/api/Cargo.toml
COPY crates/indexer/Cargo.toml crates/indexer/Cargo.toml
COPY crates/migrate/Cargo.toml crates/migrate/Cargo.toml
COPY crates/cleanup/Cargo.toml crates/cleanup/Cargo.toml
COPY crates/fixtures/Cargo.toml crates/fixtures/Cargo.toml
COPY crates/bench/Cargo.toml crates/bench/Cargo.toml
COPY crates/itest/Cargo.toml crates/itest/Cargo.toml

RUN mkdir -p crates/core/src crates/api/src crates/indexer/src crates/migrate/src crates/cleanup/src crates/fixtures/src crates/bench/src crates/itest/src \
    && echo "fn main() {}" > crates/api/src/main.rs \
    && echo "fn main() {}" > crates/indexer/src/main.rs \
    && echo "fn main() {}" > crates/migrate/src/main.rs \
    && echo "fn main() {}" > crates/cleanup/src/main.rs \
    && echo "fn main() {}" > crates/fixtures/src/main.rs \
    && echo "fn main() {}" > crates/bench/src/main.rs \
    && echo "fn main() {}" > crates/itest/src/main.rs \
    && echo "" > crates/core/src/lib.rs \
    && cargo build --release --locked || true

# Real sources. The fixture artifacts are embedded into the fixture binary, and
# the migrations are embedded into every binary through sqlx::migrate!.
COPY crates ./crates
COPY migrations ./migrations
COPY fixtures/artifacts ./fixtures/artifacts

RUN touch crates/*/src/main.rs crates/fixtures/src/bin/verify.rs crates/core/src/lib.rs \
    && cargo build --release --locked --bins \
    && strip target/release/explorer-api target/release/explorer-indexer \
             target/release/explorer-migrate target/release/explorer-cleanup \
             target/release/explorer-fixtures \
             target/release/explorer-verify target/release/explorer-bench \
             target/release/explorer-itest

FROM debian:trixie-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 explorer \
    && useradd --system --uid 10001 --gid explorer --home-dir /nonexistent --shell /usr/sbin/nologin explorer

COPY --from=builder /src/target/release/explorer-api /usr/local/bin/explorer-api
COPY --from=builder /src/target/release/explorer-indexer /usr/local/bin/explorer-indexer
COPY --from=builder /src/target/release/explorer-migrate /usr/local/bin/explorer-migrate
COPY --from=builder /src/target/release/explorer-cleanup /usr/local/bin/explorer-cleanup
COPY --from=builder /src/target/release/explorer-fixtures /usr/local/bin/explorer-fixtures
COPY --from=builder /src/target/release/explorer-verify /usr/local/bin/explorer-verify
COPY --from=builder /src/target/release/explorer-bench /usr/local/bin/explorer-bench
COPY --from=builder /src/target/release/explorer-itest /usr/local/bin/explorer-itest

USER 10001:10001
ENV RUST_LOG=info

# The API is the default process; the other services override the command.
EXPOSE 8080
CMD ["/usr/local/bin/explorer-api"]
