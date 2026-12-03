#!/usr/bin/env bash
# Sauvegarde complète et chiffrée de la pile Compose (DP-04) : base du studio, base Keycloak
# (royaume, utilisateurs, MFA) et médias. Destination : BACKUP_DIR, à placer sur un disque
# externe ou un partage réseau, puis à synchroniser hors de l'hôte (rclone, rsync…).
#
#   BACKUP_DIR=/Volumes/Sauvegardes/studio scripts/backup.sh
#
# Variables : BACKUP_DIR (obligatoire), BACKUP_PASSPHRASE_FILE (défaut ~/.config/studio/backup.pass,
# créé avec `openssl rand -base64 48`, droits 600, à conserver AUSSI hors de l'hôte),
# BACKUP_KEEP_DAYS (défaut 14), COMPOSE_PROJECT_NAME (défaut studio).
# Planification quotidienne : launchd (macOS) ou cron, voir DEPLOYMENT.md.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${BACKUP_DIR:?BACKUP_DIR requis (disque externe ou partage réseau)}"
PASS="${BACKUP_PASSPHRASE_FILE:-$HOME/.config/studio/backup.pass}"
KEEP="${BACKUP_KEEP_DAYS:-14}"
PROJECT="${COMPOSE_PROJECT_NAME:-studio}"
[[ -r "$PASS" ]] || { echo "phrase de passe introuvable : $PASS" >&2; exit 1; }
compose=(docker compose -p "$PROJECT" --env-file .env -f infra/compose/compose.yaml)

stamp="$(date -u +%Y%m%dT%H%M%SZ)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
umask 077

echo "→ base du studio"
"${compose[@]}" exec -T postgres pg_dump -U studio -d studio -Fc > "$tmp/studio.dump"
echo "→ base Keycloak"
"${compose[@]}" exec -T postgres pg_dump -U studio -d keycloak -Fc > "$tmp/keycloak.dump"
echo "→ médias (hors fichiers temporaires)"
docker run --rm -v "${PROJECT}_studio-data:/data:ro" postgres:17-alpine tar -C /data -cf - storage > "$tmp/media.tar"

sum() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }  # Linux / macOS
(cd "$tmp" && sum studio.dump keycloak.dump media.tar > SHA256SUMS)
cat > "$tmp/manifest.json" <<JSON
{"created_at": "$stamp", "project": "$PROJECT", "git": "$(git rev-parse --short HEAD 2>/dev/null || echo inconnu)", "format": 1}
JSON

mkdir -p "$BACKUP_DIR"
out="$BACKUP_DIR/studio-$stamp.tar.enc"
tar -C "$tmp" -cf - manifest.json SHA256SUMS studio.dump keycloak.dump media.tar \
  | openssl enc -aes-256-cbc -salt -pbkdf2 -iter 200000 -pass "file:$PASS" -out "$out"
echo "✓ sauvegarde chiffrée : $out ($(du -h "$out" | cut -f1))"

# Rotation : suppression des seules archives de ce script plus anciennes que KEEP jours.
find "$BACKUP_DIR" -maxdepth 1 -type f -name 'studio-*.tar.enc' -mtime "+$KEEP" -print -delete
