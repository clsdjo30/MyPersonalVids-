#!/usr/bin/env bash
# Lance une instance isolée du studio pour les tests E2E : base recréée, fournisseurs simulés
# uniquement, connexion de développement, aucun appel payant possible (aucune clé fournie).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ADMIN_URL="${E2E_ADMIN_DATABASE_URL:-postgres://studio:studio-dev@localhost:5432/postgres}"
DB="${E2E_DB_NAME:-studio_e2e}"
PORT="${E2E_PORT:-8090}"
WORK="${E2E_WORK_DIR:-$ROOT/target/e2e}"
BIN="${STUDIO_BIN:-$ROOT/target/debug/studio}"

psql "$ADMIN_URL" -qc "DROP DATABASE IF EXISTS $DB WITH (FORCE)" -c "CREATE DATABASE $DB"
rm -rf "$WORK" && mkdir -p "$WORK/storage" "$WORK/work"

# Les clés commerciales sont explicitement vidées : seuls les fournisseurs simulés et locaux existent.
exec env -u OPENAI_API_KEY -u ELEVENLABS_API_KEY -u FAL_KEY -u HEYGEN_API_KEY -u REPLICATE_API_TOKEN -u RUNPOD_API_KEY \
  STUDIO_ENV=test \
  DATABASE_URL="${ADMIN_URL%/*}/$DB" \
  LISTEN_ADDR="127.0.0.1:$PORT" \
  APP_ORIGIN="http://127.0.0.1:$PORT" \
  PUBLIC_BASE_URL="http://127.0.0.1:$PORT" \
  STATIC_DIR="$ROOT/apps/web/dist" \
  STORAGE_BACKEND=local STORAGE_LOCAL_ROOT="$WORK/storage" WORK_DIR="$WORK/work" \
  CATALOG_PATH="$ROOT/config/catalog.yaml" \
  AUTH_DEV_LOGIN=true COOKIE_SECURE=false ALLOW_SIMULATED=true AUTO_MIGRATE=true \
  MOCK_LATENCY_MS="${MOCK_LATENCY_MS:-300}" RATE_LIMIT_PER_MIN=10000 \
  SIGNING_SECRET="e2e-only-signing-secret-not-for-production-000" \
  RUST_LOG="${RUST_LOG:-warn,studio_api=info}" \
  "$BIN" all
