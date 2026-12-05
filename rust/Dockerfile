# ─────────────────────────────────────────────────────────────────
# Dockerfile for the Rust port (rust/)
# Multi-stage build: compile binary → ship minimal runtime
# Multi-arch: linux/amd64 + linux/arm64 via TARGETARCH-aware cross
# compilation (builder always runs on $BUILDPLATFORM, never qemu,
# because aws-lc-rs does not survive emulation).
#
# NOTE: build context is the REPO ROOT (not rust/), because the crate
# embeds ../src/tools.json at compile time:
#   docker build -f rust/Dockerfile -t appstore-connect-mcp-rust .
#   docker build -f rust/Dockerfile --build-arg BIN=play-mcp -t appstore-connect-mcp:gplay .
#   docker build -f rust/Dockerfile --build-arg BIN=msstore-mcp -t appstore-connect-mcp:msstore .
# BIN picks which server ships (appstore-connect-mcp | play-mcp | msstore-mcp); all are built.
# ─────────────────────────────────────────────────────────────────

# ── Stage 1: Build ───────────────────────────────────────────────
# --platform=$BUILDPLATFORM keeps the builder on the native arch so
# cross-compilation happens with a real toolchain instead of qemu.
# Pin to bookworm to match the runtime stage (rust:1-slim now ships trixie glibc 2.41)
FROM --platform=$BUILDPLATFORM rust:1-slim-bookworm AS builder

ARG TARGETARCH
ARG BUILDPLATFORM

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential cmake perl pkg-config clang libclang-dev \
        $( [ "$TARGETARCH" = "arm64" ] && echo gcc-aarch64-linux-gnu g++-aarch64-linux-gnu libc6-dev-arm64-cross || true ) \
        $( [ "$TARGETARCH" = "amd64" ] && echo gcc-x86-64-linux-gnu g++-x86-64-linux-gnu libc6-dev-amd64-cross || true ) \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Manifest first for better cache behavior, then sources
COPY rust/Cargo.toml rust/Cargo.lock ./
COPY rust/src ./src
# The crate embeds the shared generated catalog via include_str!("../tools.json")
# (must land flat in /build next to src/, matching the crate layout)
COPY rust/tools.json ./tools.json
# Same for the curated task recipes (knowledge.rs: include_str!("../recipes.json"))
COPY rust/recipes.json ./recipes.json
# Google Play catalog + recipes (data.rs / knowledge.rs include_str!("../gplay-*.json"))
COPY rust/gplay-tools.json ./gplay-tools.json
COPY rust/gplay-recipes.json ./gplay-recipes.json
# Microsoft Store catalog + recipes (data.rs / knowledge.rs include_str!("../msstore-*.json"))
COPY rust/msstore-tools.json ./msstore-tools.json
COPY rust/msstore-recipes.json ./msstore-recipes.json
# Demo fixtures and the codegen client helpers are embedded too
# (demo.rs / codegen.rs include_str!("../demo/…"), ("../helpers/…"))
COPY rust/demo ./demo
COPY rust/helpers ./helpers

# ── Cross/native build ───────────────────────────────────────────
# aws-lc-sys (via cmake) needs CC/CXX pointed at the cross toolchain,
# and bindgen needs clang told the target triple.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/build/target \
    set -eux; \
    BUILDARCH="$(printf '%s' "$BUILDPLATFORM" | cut -d/ -f2)"; \
    if [ "$TARGETARCH" = "$BUILDARCH" ]; then \
        cargo build --release --locked; \
        cp target/release/appstore-connect-mcp target/release/play-mcp target/release/msstore-mcp /usr/local/bin/; \
    elif [ "$TARGETARCH" = "arm64" ]; then \
        rustup target add aarch64-unknown-linux-gnu; \
        export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
               CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
               CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++ \
               AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar \
               BINDGEN_EXTRA_CLANG_ARGS="--target=aarch64-linux-gnu --sysroot=/usr/aarch64-linux-gnu"; \
        cargo build --release --locked --target aarch64-unknown-linux-gnu; \
        cp target/aarch64-unknown-linux-gnu/release/appstore-connect-mcp target/aarch64-unknown-linux-gnu/release/play-mcp target/aarch64-unknown-linux-gnu/release/msstore-mcp /usr/local/bin/; \
    elif [ "$TARGETARCH" = "amd64" ]; then \
        rustup target add x86_64-unknown-linux-gnu; \
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
               CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
               CXX_x86_64_unknown_linux_gnu=x86_64-linux-gnu-g++ \
               AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar \
               BINDGEN_EXTRA_CLANG_ARGS="--target=x86_64-linux-gnu --sysroot=/usr/x86_64-linux-gnu"; \
        cargo build --release --locked --target x86_64-unknown-linux-gnu; \
        cp target/x86_64-unknown-linux-gnu/release/appstore-connect-mcp target/x86_64-unknown-linux-gnu/release/play-mcp target/x86_64-unknown-linux-gnu/release/msstore-mcp /usr/local/bin/; \
    else \
        echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1; \
    fi

# ── Stage 2: Runtime ─────────────────────────────────────────────
FROM debian:bookworm-slim AS runtime

# Which server to ship: appstore-connect-mcp (default), play-mcp (Google Play) or msstore-mcp (Microsoft Store).
ARG BIN=appstore-connect-mcp

LABEL org.opencontainers.image.title="appstore-connect-mcp-rust" \
      org.opencontainers.image.description="Rust MCP server for Apple App Store Connect API (4 tools, 1216 operations)" \
      org.opencontainers.image.source="https://github.com/topcheer/appstore-connect-mcp" \
      org.opencontainers.image.licenses="MIT"

# Non-root runtime user. ca-certificates is required: reqwest (rustls platform
# verifier) loads the system roots, and without the package the client builder
# fails and the server panics at startup ("No CA certificates were loaded").
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 app \
    && useradd --uid 10001 --gid app --no-create-home app

COPY --from=builder /usr/local/bin/${BIN} /usr/local/bin/server

# Default to HTTP transport in Docker (parity with the TypeScript image)
ENV MCP_TRANSPORT=http \
    MCP_HOST=0.0.0.0 \
    MCP_PORT=3000

USER app

EXPOSE 3000

# bash ships with bookworm-slim; /dev/tcp probe avoids installing curl
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
  CMD bash -c 'exec 3<>/dev/tcp/127.0.0.1/3000 && printf "GET /health HTTP/1.0\r\n\r\n" >&3 && grep -q "\"ok\"" <&3'

ENTRYPOINT ["server"]
