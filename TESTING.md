# Tests

Principe : **aucun test n'appelle un service payant ou externe par défaut**. Les moteurs
commerciaux et RunPod sont testés contre des serveurs simulés (wiremock) reproduisant leurs
API officielles ; la chaîne complète utilise le fournisseur `mock`, qui produit de vrais
fichiers (PNG, WAV, MP4 via FFmpeg) pour que montage, rendu et FFprobe soient réellement
exercés. Les tests payants existent à part, désactivés, plafonnés (§ 6).

## 1. Résumé (2026-12-01)

| Suite | Commande | Résultat |
|---|---|---|
| Rust : unitaires + intégration PostgreSQL + HTTP | `cargo test --workspace` | 107 réussis, 3 ignorés (payants) |
| Rust : formatage, lint | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` | propre |
| Interface : types, unitaires, construction | `npm run typecheck`, `npm test`, `npm run build` | propre, 7 réussis |
| E2E Playwright (bureau + mobile Pixel 7) | `cd apps/web && npx playwright test` | 9 réussis |
| Workers RunPod (contrat) | `cd workers/runpod && python3 -m pytest -q` | 20 réussis |
| Configuration | `docker compose … config -q` (3 environnements), `caddy validate`, `shellcheck`, `actionlint` | propre |
| Image Docker | étapes interface + Rust construites ; binaire exécuté sur Debian bookworm (migrate, seed, serve, readyz, connexion, `/info`) | voir § 7 |
| Sauvegarde / restauration | `scripts/backup.sh` puis corruption puis `scripts/restore.sh` | données et médias restaurés à l'identique ; phrase de passe erronée refusée |

## 2. Prérequis locaux

- PostgreSQL 16+ accessible ; les tests créent puis suppriment une base par test.
  `export STUDIO_TEST_DATABASE_URL=postgres://studio:studio-dev@localhost:5432/postgres`
  (sans cette variable, les tests PostgreSQL et HTTP s'annoncent ignorés).
- FFmpeg, FFprobe et espeak-ng dans le `PATH`.
- Node 22 ; Python 3.11+ pour les workers.

## 3. Rust

| Fichier | Couvre |
|---|---|
| `crates/domain/src/*` | budget (70 % / 100 %, réservations, enveloppe la plus restrictive, repli), sélection (4 modes, modèle inconnu jamais promu, simulés exclus), scores (pondérations CDC, seuil 75, rejet bloquant, aveugle), timeline (validation, SRT, transitions), brief, argent, transitions de jobs, backoff |
| `crates/providers/src/*` | chaque adaptateur contre un serveur simulé (OpenAI, ElevenLabs, fal.ai, HeyGen, Replicate, RunPod, Ollama), normalisation des erreurs, disjoncteur, anti-SSRF, masquage des secrets, échappement FFmpeg, injection de pannes du simulateur |
| `crates/render/src/tests.rs` | rendu réel d'une timeline complète puis FFprobe (codec, résolution, durée), export carré et paysage, doublage |
| `crates/storage` | clés, aller-retour local, liens signés |
| `crates/jobs/tests/pg.rs` | migrations et import idempotents, `SKIP LOCKED` sans double attribution, job TTS de bout en bout avec coût et média, budget jamais dépassé sous concurrence, confirmation au-delà du seuil, annulation et libération, reprise après interruption **sans resoumission**, échec transitoire puis succès, échec non relançable, boucle de worker et arrêt propre, pipeline publicitaire jusqu'à l'export, charge simultanée (T10) |
| `crates/api/tests/http.rs` | authentification, CSRF, rôles, isolation des propriétaires, cycle de vie d'un job via l'API, téléversement et lecture partielle (Range), liens signés, règles de consentement et de publication, limitation de débit sur l'authentification |
| `crates/api/tests/openapi.rs` | chaque route du code figure dans `docs/openapi.yaml` |

## 4. Interface et E2E

- `apps/web/src/**/*.test.ts` : formatage, présence de toutes les clés de traduction
  utilisées et des libellés d'énumérations, pluriels.
- `apps/web/e2e/` (Playwright) lance une vraie instance (`scripts/e2e-server.sh` : base
  recréée, moteurs simulés uniquement, clés commerciales retirées de l'environnement) :
  - `navigation.spec.ts` : redirection vers la connexion, 15 écrans sans erreur, flux
    temps réel connecté, rôle lecteur empêché de lancer une génération ;
  - `production.spec.ts` : parcours publicitaire complet jusqu'à l'export de publication,
    confirmation budgétaire, références d'acteur, montage manuel et rendu ;
  - `mobile.spec.ts` : navigation par tiroir sur Pixel 7.

## 5. Workers RunPod

`workers/runpod/tests/test_contract.py` : charge utile identique à celle du studio, faux
stockage S3 local (GET/PUT), backend factice (`STUDIO_WORKER_FAKE=1`) ; validation,
tâches refusées, téléchargement borné, reprises de téléversement (5xx/429) mais pas sur 403,
URL non http refusées, importabilité des familles réelles sans GPU.

## 6. Tests payants (séparés, explicites, plafonnés)

`crates/providers/tests/live.rs`, tous `#[ignore]` :

```bash
STUDIO_LIVE_TESTS=i-accept-costs STUDIO_LIVE_MAX_MICROS=50000 OPENAI_API_KEY=… \
  cargo test -p studio-providers --test live -- --ignored --exact live_openai_text --nocapture
```

Chaque test estime son coût et refuse de partir au-delà du plafond. Coûts indicatifs :
`live_openai_text` ≈ 0,0002 USD, `live_elevenlabs_tts` ≈ 0,004 USD,
`live_runpod_endpoint_health` gratuit. En CI : workflow manuel « Tests payants » avec phrase
de confirmation et environnement GitHub protégé. **Aucun n'a été exécuté à ce jour.**

## 7. Vérifications d'infrastructure réalisées

- Étapes `web` et `build` du Dockerfile construites (`--locked`) ; l'étape d'exécution
  (paquets Debian FFmpeg/espeak-ng) n'a pas pu être construite dans l'environnement de
  développement (dépôts Debian inaccessibles) : elle l'est par la CI (`docker.yml`, amd64 et
  arm64 natifs).
- Binaire exécuté sur `debian:bookworm-slim` avec PostgreSQL 17 et Redis 7.4 en conteneurs :
  migrations, import du catalogue (9 fournisseurs, 33 modèles), `readyz` (base + stockage),
  interface servie, connexion, `/info` (limitation de débit via Redis), refus de démarrer en
  semi-production sans OIDC ou avec la connexion de développement.
- Script d'initialisation PostgreSQL : base et rôle `keycloak` créés et utilisables.
- **Non vérifié ici** : démarrage de Keycloak et parcours OIDC réel (image Keycloak
  inaccessible depuis l'environnement de développement). Le flux est couvert par les tests
  unitaires (PKCE, vérifications des jetons) ; à valider au premier lancement sur le Mac mini
  (DEPLOYMENT.md § 2).

## 8. Recette manuelle restante (CDC01 §7)

À faire par l'utilisateur, car elle exige des moteurs réels ou un jugement humain :
T02/T03 avec moteurs réels (qualité, synchronisation labiale, cohérence d'acteur), T07
(comparatif d'au moins deux modèles réels par tâche critique), T10 sur le Mac mini avec deux
jobs RunPod réels. Le comparateur à l'aveugle de l'interface sert de support.
