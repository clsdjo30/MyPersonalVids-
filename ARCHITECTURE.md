# Architecture

Monolithe modulaire Rust (ADR-001) : un binaire `studio` aux rôles multiples (`serve`,
`worker`, `all`, `migrate`, `seed`, `check-config`), une base PostgreSQL source de vérité, une
interface React servie par l'API, et des moteurs IA externes appelés derrière un contrat
unique. Chaque crate est extractible en service séparé si la charge l'exige.

```
                 navigateur (bureau, tablette, mobile)
                              │ HTTPS
                          ┌───▼───┐
                          │ Caddy │  TLS, en-têtes, compression
                          └─┬───┬─┘
                /auth/*     │   │  /*
             ┌──────────────▼┐ ┌▼─────────────────────────────┐
             │   Keycloak    │ │ studio serve (Axum)           │
             │ OIDC, MFA,    │ │ BFF OIDC · API REST · SSE     │
             │ rôles         │ │ interface React statique      │
             └──────┬────────┘ └──┬──────────────┬────────────┘
                    │             │ SQL, NOTIFY   │ rate limit
             ┌──────▼─────────────▼──┐      ┌─────▼────┐
             │ PostgreSQL             │      │  Redis   │ (facultatif)
             │ studio · keycloak      │      └──────────┘
             └──────▲─────────────────┘
                    │ SKIP LOCKED, leases, LISTEN
             ┌──────┴──────────────────────────────┐
             │ studio worker                        │──► FFmpeg / FFprobe (local)
             │ files ai · render · system           │──► Ollama, espeak-ng (local, gratuit)
             │ orchestrateur · budget · maintenance │──► RunPod Serverless (workers Python)
             └──────────────┬──────────────────────┘──► API commerciales (OpenAI, ElevenLabs,
                            │                           fal.ai → Kling/Veo/Seedance, HeyGen, Replicate)
                     stockage médias : local ou S3 (liens signés)
```

## Crates

| Crate | Responsabilité | Dépend de |
|---|---|---|
| `domain` | Types et règles pures : jobs et transitions, capacités, argent (micro-unités), budget, sélection de modèle, grilles de score, timeline, brief | — |
| `storage` | `object_store` local/S3, clés validées, liens signés HMAC, URL pré-signées | domain |
| `providers` | Trait `Provider` (capabilities, estimate, submit, status, cancel, fetch_result, actual_cost, health), client HTTP anti-SSRF, disjoncteur, adaptateurs | domain |
| `render` | Compilation timeline → graphe FFmpeg (découpe, recadrage, transitions, logo, sous-titres ASS, mixage), FFprobe | domain |
| `jobs` | File durable, orchestrateur, pipelines, budget, catalogue, benchmarks, publication, maintenance, événements | toutes |
| `api` | Axum : authentification, routes, SSE, configuration, binaire | toutes |

## Cycle de vie d'un job

```
POST /api/v1/jobs ──► estimation ──► réservation budgétaire (transaction) ──► queued
                          │                  │ au-delà du seuil                │ NOTIFY studio_job_wake
                          │                  └──► awaiting_confirmation ──(confirm)┘
                          ▼
worker : claim (FOR UPDATE SKIP LOCKED, lease 90 s, heartbeat) ──► running
   ├─ sélection du modèle (mode économique / équilibré / qualité / manuel, disponibilité, licence)
   ├─ construction de la requête (script, voix, acteur, médias → URL signées si distant)
   ├─ submit ──► waiting_provider ──► status (polling borné) ──► fetch_result
   ├─ ingestion des sorties (MIME réel, durée, empreinte) → assets ; coût réel → ledger
   └─ succeeded │ failed (erreur normalisée) │ retry (backoff + jitter, borné)
                └─ repli vers un autre modèle seulement s'il n'est pas plus cher, ou si
                   l'utilisateur a préapprouvé le plafond (FI-06)
```

- **Idempotence** : en-tête `Idempotency-Key` sur la création ; clé `job_id-attempt` envoyée
  aux fournisseurs ; un job interrompu (lease expirée) reprend le suivi de la soumission
  existante au lieu de resoumettre (pas de double facturation).
- **Annulation** : immédiate si `queued`, sinon demandée au fournisseur ; la réservation non
  consommée est libérée.
- **Événements** : chaque transition écrit `job_events` et fait `pg_notify` ; l'API relaie
  vers `/api/v1/events` (SSE), reprise par `Last-Event-ID`.

## Pipelines

Le pipeline publicitaire (`POST /pipelines`) enchaîne des jobs enfants : script → voix →
visuel d'acteur → avatar parlant ou image→vidéo → montage automatique (timeline, sous-titres
issus de la transcription ou du script, logo, CTA) → rendu FFmpeg → export. L'estimation
globale (`/pipelines/estimate`) est présentée avant lancement. Chaque étape reste
modifiable à la main (script, timeline, rendu).

## Données

Schéma : `migrations/0001_initial.sql`. Toutes les ressources portent un UUID, des dates UTC
et un `owner_id` ; toutes les requêtes filtrent par propriétaire (ADR-010).

| Groupe | Tables |
|---|---|
| Identité, audit | `users`, `web_sessions` (identifiant haché), `oidc_login_states`, `audit_events` |
| Contenu | `brands`, `products`, `projects`, `scripts` (versions), `voices`, `actors`, `actor_references`, `assets` |
| Moteurs | `providers`, `models` (version, capacités, licence, tarif, GPU, statistiques, maturité), `fx_rates` |
| Exécution | `jobs`, `job_attempts`, `job_events`, `provider_callbacks` |
| Finances | `budgets`, `cost_ledger` (réservé, libéré, réel, à confirmer, ajustement ; devise d'origine + référence) |
| Production | `edits` (timeline JSON), `renders` (rapport FFprobe, approbation) |
| Évaluation | `benchmarks`, `benchmark_runs` (scores auto + humains à l'aveugle) |
| Marketing | `campaigns`, `ad_variants`, `calendar_entries`, `publications`, `performance_metrics` |
| Préférences | `settings` |

Les secrets (clés API, secrets OIDC, phrase de sauvegarde) ne sont jamais en base : ils
viennent de l'environnement (ADR-003, SECURITY.md).

## Authentification

BFF confidentiel (ADR-003) : `/auth/login` → Keycloak (Authorization Code + PKCE S256, state,
nonce) → `/auth/callback` vérifie la signature JWKS, l'issuer, l'audience, l'expiration,
le nonce et `azp`, crée une session serveur (cookie `__Host-` HttpOnly, Secure, SameSite=Lax)
et un jeton CSRF exigé sur toute écriture. Les intégrations utilisent un jeton Bearer
d'audience `studio-api` (compte de service Keycloak). Rôles : `admin`, `operator`
(production), `viewer` (lecture).

## Interface

React 19 + TypeScript strict, routage paresseux, TanStack Query (cache invalidé par les
événements SSE), i18next (dictionnaire français complet, pluriels), Tailwind 4. 15 écrans :
Tableau de bord, Projets, Personnages, Voix, Création, Montage, Médias, Campagnes,
Calendrier, Générations, Modèles, Comparateur, Finances, Paramètres, Administration. Mise en
page à tiroir sous 1024 px, cibles tactiles ≥ 40 px.

## Workers RunPod

`workers/runpod` (ADR-017) : un socle Python commun et six familles (image, matting, voice,
video, lipsync, transcribe). Entrée JSON validée, médias lus et sorties écrites par URL
pré-signées : le worker ne détient aucun secret. Voir `workers/runpod/README.md`.
