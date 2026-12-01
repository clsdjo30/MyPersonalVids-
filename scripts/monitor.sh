#!/usr/bin/env bash
# Surveillance légère de la pile Compose (DP-07), à planifier toutes les 15 min (launchd/cron).
# Vérifie : disponibilité HTTPS, disque, mémoire des conteneurs, jobs bloqués, échecs récents,
# dépenses du mois vs budget mensuel, expiration du certificat TLS.
# Code de sortie 0 = tout va bien, 1 = au moins une alerte (affichée sur la sortie standard).
# Option : MONITOR_NOTIFY=macos affiche une notification système sur le Mac mini.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
PROJECT="${COMPOSE_PROJECT_NAME:-studio}"
compose=(docker compose -p "$PROJECT" --env-file .env -f infra/compose/compose.yaml)
DOMAIN="$(grep -E '^STUDIO_DOMAIN=' .env 2>/dev/null | cut -d= -f2)"; DOMAIN="${DOMAIN:-studio.localhost}"
alerts=()
alert() { alerts+=("$1"); }

# 1. Disponibilité de bout en bout (Caddy → API → base + stockage).
ready=$(curl -sk --max-time 10 "https://$DOMAIN/api/v1/readyz" || true)
[[ "$ready" == *'"status":"ready"'* ]] || alert "API non prête : ${ready:-aucune réponse}"

# 2. Disque (seuils CDC03 : 70 % alerte, 85 % critique).
used=$(docker run --rm -v "${PROJECT}_studio-data:/data:ro" postgres:17-alpine df -P /data | awk 'NR==2{gsub("%","",$5); print $5}')
if [[ -n "$used" ]]; then
  ((used >= 85)) && alert "disque critique : ${used} % utilisé"
  ((used >= 70 && used < 85)) && alert "disque : ${used} % utilisé"
fi

# 3. Mémoire des conteneurs (> 90 % de leur limite).
while read -r name pct; do
  p=${pct%%.*}; p=${p%\%}
  [[ "$p" =~ ^[0-9]+$ ]] && ((p >= 90)) && alert "mémoire $name : $pct"
done < <(docker stats --no-stream --format '{{.Name}} {{.MemPerc}}' 2>/dev/null | grep "^${PROJECT}-")

# 4. Jobs et dépenses (requêtes en lecture seule).
q() { "${compose[@]}" exec -T postgres psql -U studio -d studio -tAc "$1" 2>/dev/null; }
stuck=$(q "SELECT count(*) FROM jobs WHERE status IN ('running','waiting_provider') AND heartbeat_at < now() - interval '15 minutes'")
[[ "${stuck:-0}" -gt 0 ]] && alert "$stuck job(s) sans battement de cœur depuis 15 min"
failed=$(q "SELECT count(*) FROM jobs WHERE status = 'failed' AND updated_at > now() - interval '1 hour'")
[[ "${failed:-0}" -ge 5 ]] && alert "$failed échecs de jobs dans la dernière heure"
spend=$(q "SELECT b.owner_id, round(100.0 * COALESCE(sum(CASE WHEN l.entry_type = 'released' THEN -l.reference_micros ELSE l.reference_micros END), 0) / NULLIF(b.limit_micros, 0)) FROM budgets b LEFT JOIN cost_ledger l ON l.owner_id = b.owner_id AND l.created_at >= date_trunc('month', now()) AND NOT l.is_test WHERE b.scope = 'monthly' GROUP BY b.owner_id, b.limit_micros")
while IFS='|' read -r _owner pct; do
  [[ "$pct" =~ ^[0-9]+$ ]] && ((pct >= 70)) && alert "budget mensuel consommé à ${pct} %"
done <<<"$spend"

# 5. Certificat TLS (alerte à moins de 14 jours).
end=$(echo | openssl s_client -servername "$DOMAIN" -connect "$DOMAIN:443" 2>/dev/null | openssl x509 -noout -enddate 2>/dev/null | cut -d= -f2)
if [[ -n "$end" ]]; then
  left=$(( ( $(date -d "$end" +%s 2>/dev/null || date -j -f '%b %e %T %Y %Z' "$end" +%s) - $(date +%s) ) / 86400 ))
  ((left < 14)) && alert "certificat TLS expirant dans $left jour(s)"
fi

if ((${#alerts[@]})); then
  printf '[%s] ALERTE studio : %s\n' "$(date '+%F %T')" "${alerts[@]}"
  if [[ "${MONITOR_NOTIFY:-}" == macos ]]; then
    osascript -e "display notification \"${alerts[0]//\"/}\" with title \"Studio : ${#alerts[@]} alerte(s)\"" 2>/dev/null || true
  fi
  exit 1
fi
echo "[$(date '+%F %T')] studio : OK"
