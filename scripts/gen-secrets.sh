#!/usr/bin/env bash
# Génère le fichier .env (non versionné) à partir de .env.example en remplissant chaque secret
# vide par une valeur aléatoire forte. Ne remplace jamais un .env existant.
#   scripts/gen-secrets.sh [chemin/.env]
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-.env}"
if [[ -e "$out" ]]; then
  echo "$out existe déjà : rien n'est modifié (supprimez-le d'abord pour régénérer)." >&2
  exit 1
fi
rand() { openssl rand -base64 48 | tr -dc 'A-Za-z0-9' | head -c "${1:-40}"; }
umask 077
while IFS= read -r line; do
  case "$line" in
    POSTGRES_PASSWORD=|KEYCLOAK_DB_PASSWORD=|REDIS_PASSWORD=|KC_BOOTSTRAP_ADMIN_PASSWORD=|STUDIO_WEB_CLIENT_SECRET=|STUDIO_API_CLIENT_SECRET=|STUDIO_INTEGRATION_CLIENT_SECRET=)
      echo "${line}$(rand 32)" ;;
    SIGNING_SECRET=) echo "${line}$(rand 64)" ;;
    *) echo "$line" ;;
  esac
done < .env.example > "$out"
chmod 600 "$out"
echo "Secrets générés dans $out (droits 600). Conservez une copie hors du dépôt."
