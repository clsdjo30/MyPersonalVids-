# Studio — production audiovisuelle et publicitaire assistée par IA

Application web privée pour produire, du brief à l'export, des publicités vidéo et contenus
courts (UGC, avatars parlants, lip-sync, voix off, vidéos produit, shorts, variantes A/B),
en orchestrant des moteurs IA **locaux**, **RunPod Serverless** et **commerciaux**, avec
maîtrise des coûts, traçabilité et validation humaine avant toute publication.

Interface en français, utilisable sur ordinateur, tablette et mobile. Conçue pour un usage
personnel quotidien sur un Mac mini, et prête à évoluer vers le multi-utilisateur.

> **État** : voir [PROGRESS.md](PROGRESS.md). Les moteurs commerciaux et RunPod sont
> **intégrés** (adaptateurs testés contre des serveurs simulés reproduisant leurs API) mais
> **non validés** : aucun appel payant n'a été fait. La chaîne complète fonctionne dès
> aujourd'hui avec les moteurs **simulés** (vrais fichiers PNG/WAV/MP4) et les moteurs
> **locaux gratuits** (espeak-ng pour la voix, Ollama pour le texte s'il est installé).

## Ce que fait le studio

| Domaine | Fonctions |
|---|---|
| Création | Brief structuré, scripts versionnés, accroches, contenus (F12), pipeline publicitaire complet (F01, F10) |
| Personnages | Acteurs IA ou réels avec consentement, références visuelles, identité persistante (F02, F08) |
| Audio | Synthèse vocale française, clonage vocal avec consentement obligatoire, traduction (F03) |
| Vidéo | Image→vidéo, texte→vidéo, avatar parlant, lip-sync (F06, F07, F11, F16) |
| Montage | Timeline, sous-titres SRT et incrustés, logo, musique, export 9:16 / 1:1 / 16:9 (F04, F05) |
| Marketing | Campagnes, variantes A/B, calendrier, publications avec validation humaine, divulgation IA et affiliation (F09, F15) |
| Orchestrateur | Catalogue de modèles, 4 modes (économique, équilibré, qualité, manuel), replis, comparateur à l'aveugle |
| Finances | Estimation avant lancement, réservation atomique, plafonds, alertes 70 % / blocage 100 %, coût par vidéo exploitable |
| API | API REST authentifiée (F13, F14), OpenAPI 3.1 servi sur `/api/v1/openapi.yaml`, flux temps réel SSE |

## Démarrage rapide (Mac mini, Docker Desktop)

Prérequis : Docker Desktop (ou OrbStack), `openssl`, 8 Go de RAM libres conseillés.

```bash
git clone <dépôt> studio && cd studio
scripts/gen-secrets.sh                      # crée .env (secrets aléatoires, droits 600, non versionné)
docker compose --env-file .env -f infra/compose/compose.yaml -f infra/compose/compose.dev.yaml up -d --build
scripts/keycloak-user.sh vous@exemple.fr admin   # crée votre compte (mot de passe temporaire + TOTP imposé)
open https://studio.localhost               # accepter le certificat local (ou `caddy trust`, voir DEPLOYMENT.md)
```

La première construction compile le binaire Rust et l'interface (10 à 20 minutes). Ensuite :
connexion via Keycloak, changement du mot de passe, enrôlement TOTP, puis l'interface.

Pour la tablette ou le mobile sur le même réseau, utiliser un nom résolu sur le réseau local
(`STUDIO_DOMAIN=studio.lan`, voir [DEPLOYMENT.md](DEPLOYMENT.md) § Accès depuis d'autres appareils).

## Développement sans Docker

```bash
# PostgreSQL 16+ local, FFmpeg et espeak-ng installés (brew install postgresql@17 ffmpeg espeak-ng)
export DATABASE_URL=postgres://studio:studio-dev@localhost:5432/studio AUTH_DEV_LOGIN=true COOKIE_SECURE=false APP_ORIGIN=http://localhost:5173
cargo run --bin studio -- all               # migrations, catalogue, API :8080 et workers
cd apps/web && npm ci && npm run dev        # interface sur http://localhost:5173 (proxy /api)
```

`AUTH_DEV_LOGIN=true` affiche une connexion de développement sans Keycloak (refusée au
démarrage en semi-production).

## Organisation du dépôt

```
apps/web/            interface React + TypeScript (Vite, TanStack Query, Tailwind, i18next)
crates/domain        règles métier pures (budget, sélection, scores, timeline, brief)
crates/storage       stockage local ou S3, liens signés
crates/providers     contrat fournisseur et adaptateurs (mock, local, RunPod, OpenAI, ElevenLabs, fal.ai, HeyGen, Replicate)
crates/render        compilation de timeline et rendu FFmpeg, FFprobe
crates/jobs          file durable PostgreSQL, orchestrateur, workers, maintenance
crates/api           API Axum, authentification BFF Keycloak, binaire `studio`
workers/runpod       handlers Python RunPod Serverless par famille de modèles
migrations/          schéma PostgreSQL (SQLx)
config/catalog.yaml  catalogue initial des fournisseurs, modèles et tarifs
infra/               Dockerfile, Compose (dev/test/semi-prod), Caddy, royaume Keycloak
scripts/             secrets, utilisateurs Keycloak, sauvegarde/restauration, surveillance, E2E, OpenAPI
docs/                OpenAPI, contrats fournisseurs, modèles, publication sociale, cahiers des charges
```

## Documentation

| Document | Contenu |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Composants, flux d'un job, données, temps réel |
| [DEPLOYMENT.md](DEPLOYMENT.md) | Installation, configuration, RunPod, sauvegardes, mises à jour, semi-production |
| [SECURITY.md](SECURITY.md) | Modèle de menace, authentification, secrets, données personnelles |
| [TESTING.md](TESTING.md) | Stratégie et commandes de test, tests payants plafonnés |
| [DECISIONS.md](DECISIONS.md) | Décisions d'architecture (ADR) |
| [REQUIREMENTS_TRACEABILITY.md](REQUIREMENTS_TRACEABILITY.md) | Exigences → code → tests → statut |
| [ROADMAP.md](ROADMAP.md), [TASKS.md](TASKS.md), [PROGRESS.md](PROGRESS.md), [CHANGELOG.md](CHANGELOG.md) | Planification et suivi |
| [docs/MODELS.md](docs/MODELS.md) | Modèles retenus, licences, matériel, maturité |
| [docs/SOCIAL_PUBLISHING.md](docs/SOCIAL_PUBLISHING.md) | Publication sur les réseaux : état et conditions |
| [CLAUDE.md](CLAUDE.md) | Règles de travail pour les agents de développement |

## Règles non négociables

- Aucun secret dans Git : `.env` est généré localement et ignoré.
- Aucun appel payant, déploiement distant ou publication réelle sans autorisation explicite.
- Inscription publique désactivée ; MFA imposée ; consentement obligatoire pour une voix ou un visage réel.
- Aucune publication automatique : chaque publication exige une validation humaine et la vérification des droits.
