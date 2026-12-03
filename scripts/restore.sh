#!/usr/bin/env bash
# Restauration d'une sauvegarde produite par scripts/backup.sh (DP-04, recette T09).
# OPÉRATION DESTRUCTIVE : remplace les bases studio et keycloak et les médias actuels.
#
#   scripts/restore.sh /Volumes/Sauvegardes/studio/studio-20270101T020000Z.tar.enc [--yes]
#
# Déroulé : déchiffrement, vérification des empreintes, arrêt de l'API et des workers,
# restauration des deux bases et des médias, redémarrage. Keycloak est redémarré aussi.
set -euo pipefail
cd "$(dirname "$0")/.."
src="${1:?usage : scripts/restore.sh <archive.tar.enc> [--yes]}"
PASS="${BACKUP_PASSPHRASE_FILE:-$HOME/.config/studio/backup.pass}"
PROJECT="${COMPOSE_PROJECT_NAME:-studio}"
compose=(docker compose -p "$PROJECT" --env-file .env -f infra/compose/compose.yaml)
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

openssl enc -d -aes-256-cbc -pbkdf2 -iter 200000 -pass "file:$PASS" -in "$src" | tar -C "$tmp" -xf -
check() { if command -v sha256sum >/dev/null; then sha256sum -c SHA256SUMS; else shasum -a 256 -c SHA256SUMS; fi; }  # Linux / macOS
(cd "$tmp" && check) >/dev/null
echo "archive intègre : $(cat "$tmp/manifest.json")"

if [[ "${2:-}" != "--yes" ]]; then
  read -rp "Remplacer les données actuelles du projet « $PROJECT » ? Taper RESTAURER : " ok
  [[ "$ok" == "RESTAURER" ]] || { echo "abandon"; exit 1; }
fi

running=$("${compose[@]}" ps --services --status running)
for s in api worker keycloak caddy; do
  if grep -qx "$s" <<<"$running"; then "${compose[@]}" stop "$s" >/dev/null; fi
done
for db in studio keycloak; do
  echo "→ base $db"
  "${compose[@]}" exec -T postgres pg_restore -U studio -d "$db" --clean --if-exists --no-owner --role="$( [[ $db == keycloak ]] && echo keycloak || echo studio )" --single-transaction < "$tmp/$db.dump"
done
echo "→ médias"
docker run --rm -i -v "${PROJECT}_studio-data:/data" postgres:17-alpine sh -c 'rm -rf /data/storage && tar -C /data -xf - && chown -R 10001:10001 /data/storage' < "$tmp/media.tar"
for s in keycloak api worker caddy; do
  if grep -qx "$s" <<<"$running"; then "${compose[@]}" start "$s" >/dev/null; fi
done
echo "✓ restauration terminée"
