# Multi-stage build targeting baseline x86-64 (no SSE4.x / AVX / AVX2) for EVNODE.
FROM rust:1-trixie AS builder

WORKDIR /build

ENV RUSTFLAGS="-C target-cpu=x86-64"
ENV CFLAGS="-march=x86-64"

COPY Cargo.toml Cargo.lock .cargo/ ./
COPY .cargo ./.cargo
COPY migrations ./migrations
COPY templates ./templates
COPY static ./static
COPY src ./src

RUN cargo build --release --locked

FROM debian:13-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 daynode \
    && useradd --uid 10001 --gid 10001 --shell /usr/sbin/nologin --create-home daynode \
    && mkdir -p /data \
    && chown -R daynode:daynode /data

COPY --from=builder /build/target/release/daynode /usr/local/bin/daynode

USER daynode
WORKDIR /data

ENV DAYNODE_HOST=0.0.0.0
ENV DAYNODE_PORT=8080
ENV DAYNODE_DATABASE_URL=sqlite:///data/daynode.db?mode=rwc
ENV DAYNODE_DEFAULT_TIMEZONE=Europe/Istanbul
ENV DAYNODE_COOKIE_SECURE=false
ENV RUST_LOG=daynode=info,tower_http=info

EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

ENTRYPOINT ["/usr/local/bin/daynode"]
