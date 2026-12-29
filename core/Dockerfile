# aisp-cli with Z3. Build from the repository root, which holds the workspace
# manifest and Cargo.lock:
#
#   docker build -f core/Dockerfile -t aisp-cli .
#   docker run --rm -v "$PWD:/work:ro" aisp-cli -l formal spec.aisp
FROM rust:1-slim-bookworm AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends clang libclang-dev libz3-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY core/crates core/crates
RUN cargo build --locked --release -p aisp-cli

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libz3-4 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home aisp
COPY --from=builder /build/target/release/aisp-cli /usr/local/bin/aisp-cli
# Fails the build if the binary cannot load its libraries.
RUN aisp-cli --version
USER aisp
WORKDIR /work
ENTRYPOINT ["aisp-cli"]
CMD ["--help"]
