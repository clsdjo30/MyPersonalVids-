#!/bin/sh
# Crée la base et le rôle dédiés à Keycloak au premier démarrage de PostgreSQL
# (exécuté une seule fois, sur un volume vide). Le mot de passe vient de l'environnement.
set -eu
: "${KEYCLOAK_DB_PASSWORD:?KEYCLOAK_DB_PASSWORD requis}"
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
  -v kc_pass="$KEYCLOAK_DB_PASSWORD" <<'SQL'
SELECT format('CREATE ROLE keycloak LOGIN PASSWORD %L', :'kc_pass') \gexec
CREATE DATABASE keycloak OWNER keycloak;
REVOKE ALL ON DATABASE keycloak FROM PUBLIC;
REVOKE ALL ON DATABASE studio FROM PUBLIC;
SQL
