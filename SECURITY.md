# Sécurité

## Signaler une vulnérabilité

Dépôt personnel : ne pas ouvrir d'issue publique. Contacter le propriétaire du dépôt par
message privé GitHub, avec les étapes de reproduction.

## Périmètre et menaces principales

| Menace | Mesures |
|---|---|
| Accès non autorisé à l'application | Keycloak (OIDC Authorization Code + PKCE S256), inscription désactivée, MFA TOTP obligatoire (action requise par défaut), politique de mot de passe (12 caractères min.), protection anti-force brute, limitation de débit sur `/auth/*` |
| Vol de session | Session serveur ; cookie `__Host-` HttpOnly, Secure, SameSite=Lax ; identifiant stocké haché (SHA-256) ; expiration 12 h ; aucun jeton dans `localStorage` |
| CSRF | Jeton CSRF par session exigé sur toute écriture (`X-CSRF-Token`, comparaison en temps constant) + contrôle de l'en-tête `Origin` |
| Redirection ouverte | `return_to` limité aux chemins internes (`safe_return_to`, testé) |
| Jetons falsifiés | Signature JWKS, issuer, audience, expiration, nonce et `azp` vérifiés ; Bearer API limité à l'audience `studio-api` |
| Accès aux données d'autrui | `owner_id` filtré dans chaque requête (test `data_is_isolated_between_owners`), rôles `admin` / `operator` / `viewer` vérifiés côté serveur |
| SSRF via URL de fournisseur | Client HTTP sortant : schémas http(s) seulement, résolution DNS puis refus des adresses privées, de bouclage, lien-local et métadonnées ; liste des hôtes autorisés par fournisseur pour les téléchargements de résultats ; jeton d'API joint uniquement aux domaines du fournisseur |
| Fichiers malveillants | Type MIME déterminé par le contenu (pas par l'extension), taille max (`MAX_UPLOAD_MB`), durée max, FFprobe dans un processus séparé avec délai ; noms de fichiers assainis ; médias servis en `Content-Disposition` sûr et `nosniff` |
| Injection FFmpeg | Graphes de filtres construits avec échappement des textes et des chemins (tests `wrapping`, `path_escaping`, `colors_and_escape`) ; jamais de shell |
| Dépenses non maîtrisées | Estimation avant lancement, réservation atomique, plafonds par job / projet / mois / tests, confirmation au-delà d'un seuil, repli jamais plus cher sans préapprobation, RunPod à 0 worker actif |
| Fuite de secrets | Secrets uniquement dans l'environnement (`.env` généré, droits 600, ignoré par Git) ; masquage dans les journaux (`redaction`) ; configuration journalisée sans secrets ; images sans secrets ; analyse gitleaks en CI |
| Publication indésirable | Aucune publication automatique : approbation humaine, droits vérifiés, divulgation IA et affiliation obligatoires ; connecteurs sociaux absents (export manuel) |
| Usurpation de voix ou de visage | Clonage vocal et acteurs « personne réelle » impossibles sans pièce de consentement (contrainte en base) ; révocation immédiate |
| Déni de service local | Limitation de débit globale (Redis ou mémoire), limites de concurrence par file, un rendu simultané, limites mémoire Compose |

## Secrets

- Générés par `scripts/gen-secrets.sh` (aléatoires, 32 à 64 caractères) dans `.env`.
- Jamais commités : `.env`, `.env.*` (sauf `.env.example`), `infra/compose/secrets/` sont
  ignorés. Le royaume Keycloak versionné ne contient que des références `${VARIABLE}`.
- Clés distinctes par environnement : un `.env` par hôte ; les tests et la CI n'utilisent
  aucune clé réelle (les clés commerciales sont explicitement retirées de l'environnement
  E2E).
- **Rotation** : régénérer la valeur dans `.env`, puis
  - `SIGNING_SECRET` : redémarrer api et worker (les liens signés en cours expirent) ;
  - secrets clients Keycloak : console Keycloak → client → Credentials → Regenerate, reporter
    dans `.env`, redémarrer api ;
  - mots de passe PostgreSQL / Redis : `ALTER ROLE … PASSWORD`, puis redémarrer ;
  - clés fournisseurs : révoquer chez le fournisseur, remplacer, redémarrer api et worker.
- La phrase de passe des sauvegardes vit hors du dépôt (`~/.config/studio/backup.pass`) et
  doit être conservée aussi hors de l'hôte.

## Comptes et récupération

- Création d'utilisateur : `scripts/keycloak-user.sh` (mot de passe temporaire saisi sans
  écho, transmis par l'entrée standard).
- Mot de passe oublié : un administrateur réinitialise via le script ou la console
  (mot de passe temporaire). La réinitialisation par e-mail suppose un serveur SMTP configuré
  dans le royaume (non activé par défaut).
- Perte du second facteur : console Keycloak → Utilisateurs → Identifiants → supprimer
  l'OTP ; l'utilisateur en enrôle un nouveau à la connexion suivante.
- Perte totale de l'accès administrateur : `docker compose exec keycloak
  /opt/keycloak/bin/kc.sh bootstrap-admin user` crée un administrateur temporaire du royaume
  `master` (accès shell à l'hôte requis).

## Données personnelles

- Visages, voix et consentements sont des données personnelles : stockage privé, liens
  signés à durée limitée, aucune URL publique permanente.
- Export complet (Paramètres → Compte) et suppression d'un média (logique puis physique).
- Journal d'audit des connexions, échecs, exports, maintenances et opérations sensibles,
  sans contenu sensible ; adresse IP conservée pour la sécurité.
- Sauvegardes chiffrées avant de quitter l'hôte (ADR-020).

## En-têtes HTTP

Caddy : HSTS, `Content-Security-Policy` restrictive (`default-src 'self'`, aucune source
externe), `Permissions-Policy`, `Referrer-Policy`, suppression de `Server`. API :
`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Cache-Control: no-store` par
défaut, CORS limité à `APP_ORIGIN`.

## Dépendances

`cargo audit` et `npm audit --omit=dev --audit-level=high` en CI. État au 2026-12-01 :
aucune vulnérabilité connue ; trois avertissements « non maintenu » sans correctif disponible
(`chrono` RUSTSEC-2026-0543, `humantime` RUSTSEC-2026-0542, `unsafe-libyaml`
RUSTSEC-2024-0449, ce dernier via `serde_yaml` pour la lecture du catalogue) : à remplacer
quand une alternative stable existe.
