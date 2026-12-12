# syntax=docker/dockerfile:1
#
# Two images from one file:
#
#   lab     every binary of this package, built with the feature debug-mcp. Each service of the lab
#           runs it with another command. A new file src/bin/<name>.rs needs no change here.
#   tools   the toolchain, a JRE with TLC, and python3. scripts/lab.sh runs the checks, the tests
#           and the models in it, so that the host needs none of them.
#
# The lab is the only place this package runs, so every build uses the dev profile.

FROM rust:1.98-slim-bookworm AS base
# The toolchain of the image, not a second one that rustup would fetch for rust-toolchain.toml.
ENV RUSTUP_TOOLCHAIN=${RUST_VERSION}
# cmake, pkg-config and the two libraries are for the C parts of Kafka, PostgreSQL and TLS clients.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential cmake pkg-config libssl-dev zlib1g-dev \
    && rm -rf /var/lib/apt/lists/*

FROM base AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo install --path . --root /out --debug --locked --features debug-mcp

FROM base AS tools
RUN mkdir -p /usr/share/man/man1 \
    && apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl default-jre-headless python3 \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add clippy rustfmt
ADD --checksum=sha256:936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88 \
    https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar /opt/tla/tla2tools.jar
# scripts/lab.sh runs this image as the user of the host and mounts a volume at /cache.
RUN chmod 644 /opt/tla/tla2tools.jar && mkdir -p /cache && chmod 1777 /cache
ENV TLA2TOOLS_JAR=/opt/tla/tla2tools.jar \
    CARGO_HOME=/cache/cargo \
    CARGO_TARGET_DIR=/cache/target \
    HOME=/cache/home
WORKDIR /work

FROM debian:bookworm-slim AS lab
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /out/bin/ /usr/local/bin/
WORKDIR /lab
