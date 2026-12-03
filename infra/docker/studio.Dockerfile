# Image unique du studio (API + workers + interface) — multi-architecture (linux/amd64, linux/arm64).
#   docker buildx build -f infra/docker/studio.Dockerfile --platform linux/arm64,linux/amd64 -t studio:local .
# Construction native sur chaque architecture (pas de compilation croisée) : sur Mac mini
# Apple Silicon, `docker compose build` produit directement l'image arm64.

ARG RUST_VERSION=1.97
ARG NODE_VERSION=22

# ---------------------------------------------------------------- interface React
FROM node:${NODE_VERSION}-bookworm-slim AS web
WORKDIR /web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci --no-audit --no-fund
COPY apps/web/ ./
RUN npm run build

# ---------------------------------------------------------------- binaire Rust
FROM rust:${RUST_VERSION}-slim-bookworm AS build
# TLS en pur Rust (rustls) : aucune dépendance système supplémentaire à la compilation.
WORKDIR /src
COPY Cargo.toml Cargo.lock clippy.toml ./
COPY crates ./crates
COPY migrations ./migrations
COPY docs/openapi.yaml ./docs/openapi.yaml
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin studio && cp target/release/studio /usr/local/bin/studio

# ---------------------------------------------------------------- exécution
FROM debian:bookworm-slim AS runtime
# FFmpeg (rendu), espeak-ng (voix locale gratuite), polices pour textes et sous-titres.
RUN apt-get update && apt-get install -y --no-install-recommends \
      ffmpeg espeak-ng fonts-dejavu-core ca-certificates tini curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 studio && useradd --system --uid 10001 --gid studio --home /data --shell /usr/sbin/nologin studio \
    && mkdir -p /data/storage /data/work /app && chown -R studio:studio /data
COPY --from=build /usr/local/bin/studio /usr/local/bin/studio
COPY --from=web /web/dist /app/web
COPY config/catalog.yaml /app/config/catalog.yaml
ENV STATIC_DIR=/app/web \
    CATALOG_PATH=/app/config/catalog.yaml \
    STORAGE_BACKEND=local STORAGE_LOCAL_ROOT=/data/storage WORK_DIR=/data/work \
    LISTEN_ADDR=0.0.0.0:8080 LOG_FORMAT=json \
    STUDIO_FONT_FILE=/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf
USER studio
WORKDIR /data
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD curl -fsS http://127.0.0.1:8080/api/v1/healthz || exit 1
ENTRYPOINT ["/usr/bin/tini", "--", "studio"]
CMD ["serve"]
