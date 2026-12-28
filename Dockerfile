# syntax=docker/dockerfile:1
# Builds the two distinct headless entry points. No desktop/WebKit dependencies.
FROM rust:1-bookworm AS builder
WORKDIR /build
COPY . .
RUN cargo build --locked --profile rpi5 -p candel-daemon -p candel-cli --bins \
 && install -D -m 0755 target/rpi5/candel-daemon /out/candel-daemon \
 && install -D -m 0755 target/rpi5/candel /out/candel \
 && /out/candel --version | grep -Eq '^candel [0-9]+\.[0-9]+\.[0-9]+'

FROM debian:bookworm-slim AS runtime
LABEL org.opencontainers.image.title="Candel local service and CLI" \
      org.opencontainers.image.url="https://candel.app" \
      org.opencontainers.image.source="https://github.com/MahanYTT/candel" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system --gid 10001 candel \
 && useradd --system --uid 10001 --gid candel --home-dir /data --shell /usr/sbin/nologin candel \
 && install -d -o candel -g candel /data \
 && mkdir -p /usr/share/doc/candel
COPY --from=builder /out/ /usr/local/bin/
COPY LICENSE NOTICE README.md /usr/share/doc/candel/
ENV CANDEL_DATA_DIR=/data CANDEL_PORT=8787
VOLUME ["/data"]
USER candel
WORKDIR /data
# Intentionally reachable only inside this container. Do not publish this private API.
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS --max-time 4 "http://127.0.0.1:$CANDEL_PORT/health" || exit 1
ENTRYPOINT ["/usr/local/bin/candel-daemon"]
