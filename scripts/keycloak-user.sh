#!/usr/bin/env bash
# Crée (ou met à jour) un utilisateur du royaume « studio » avec un rôle, via kcadm dans le
# conteneur Keycloak. Le mot de passe est demandé de façon interactive, jamais passé en argument
# ni écrit sur disque ; il est temporaire (changement imposé à la première connexion, avec
# enrôlement TOTP obligatoire).
#   scripts/keycloak-user.sh <email> [admin|operator|viewer]
set -euo pipefail
cd "$(dirname "$0")/.."
email="${1:?usage : scripts/keycloak-user.sh <email> [admin|operator|viewer]}"
role="${2:-admin}"
case "$role" in admin|operator|viewer) ;; *) echo "rôle inconnu : $role" >&2; exit 2 ;; esac
[[ -f .env ]] || { echo ".env absent : lancez scripts/gen-secrets.sh" >&2; exit 1; }
compose=(docker compose --env-file .env -f infra/compose/compose.yaml)
read -rsp "Mot de passe temporaire pour $email (12 caractères min.) : " pass; echo
[[ ${#pass} -ge 12 ]] || { echo "mot de passe trop court" >&2; exit 2; }
# Les identifiants d'administration sont lus dans l'environnement du conteneur (pas d'argument visible).
# Le mot de passe transite par l'entrée standard, pas par la ligne de commande de l'hôte.
# shellcheck disable=SC2016  # script exécuté dans le conteneur, variables développées là-bas
printf '%s\n' "$pass" | "${compose[@]}" exec -T -e NEW_EMAIL="$email" -e NEW_ROLE="$role" keycloak bash -c '
  set -euo pipefail
  IFS= read -r NEW_PASS
  kc=/opt/keycloak/bin/kcadm.sh
  $kc config credentials --server http://127.0.0.1:8080/auth --realm master \
      --user "$KC_BOOTSTRAP_ADMIN_USERNAME" --password "$KC_BOOTSTRAP_ADMIN_PASSWORD" >/dev/null
  id=$($kc get users -r studio -q email="$NEW_EMAIL" -q exact=true --fields id --format csv --noquotes | head -n1)
  if [[ -z "$id" ]]; then
    $kc create users -r studio -s username="$NEW_EMAIL" -s email="$NEW_EMAIL" -s enabled=true -s emailVerified=true >/dev/null
    id=$($kc get users -r studio -q email="$NEW_EMAIL" -q exact=true --fields id --format csv --noquotes | head -n1)
    echo "utilisateur créé : $NEW_EMAIL"
  fi
  $kc set-password -r studio --userid "$id" --new-password "$NEW_PASS" --temporary
  $kc add-roles -r studio --uid "$id" --rolename "$NEW_ROLE"
  echo "rôle $NEW_ROLE attribué à $NEW_EMAIL"
'
