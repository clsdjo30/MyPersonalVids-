# Décisions architecturales (ADR)

Format : contexte → décision → conséquences. Une décision n'est jamais supprimée ; elle est
marquée « remplacée par ADR-xxx » si elle évolue.

## ADR-001 — Monolithe modulaire Rust, un seul binaire multi-rôles

**Contexte.** CDC02 §1 impose un monolithe modulaire, avec Keycloak, worker de rendu et workers
GPU séparés. MIS §4 demande d'éviter un microservice par fonctionnalité tout en gardant les
modules extractibles.

**Décision.** Workspace Cargo avec des crates par responsabilité (`domain`, `storage`,
`providers`, `jobs`, `render`, `api`) et un binaire unique `studio` exposant des
sous-commandes : `serve` (API HTTP + BFF), `worker` (orchestration des jobs IA), `render-worker`
(FFmpeg), `migrate`, `seed`. Chaque conteneur Compose lance un rôle différent du même binaire ;
l'image du render-worker embarque FFmpeg.

**Conséquences.** Une seule chaîne de build, des modules découplés par traits, extraction
ultérieure possible d'un rôle en service autonome sans réécriture.

## ADR-002 — File durable PostgreSQL, Redis en accélérateur facultatif (contradiction MIS/CDC02)

**Contexte.** La mission (MIS §4) cite « Redis : cache et gestion des tâches ». CDC02 §1-2 indique
« Redis (optionnel au MVP) … PG fait foi » et décrit une file PostgreSQL avec `SKIP LOCKED`,
leases et heartbeat. CDC03 §3 demande de pouvoir désactiver Redis sur un hôte de 4 Go.

**Décision (révisée à l'implémentation).** La file des jobs, l'état, l'idempotence, les
événements et le ledger restent dans PostgreSQL (source de vérité, transactionnelle avec la
réservation budgétaire). Le **réveil des workers** et la **diffusion temps réel** passent
aussi par PostgreSQL : `pg_notify('studio_job_wake')` à chaque mise en file (les workers font
`LISTEN` et retombent sur un polling de quelques secondes si la connexion d'écoute tombe) et
`pg_notify` des événements de job relayés par l'API vers le flux SSE (`/api/v1/events`), avec
reprise par `Last-Event-ID` relue en base. Redis, quand `REDIS_URL` est défini, sert au
**rate limiting partagé** de l'API (fenêtre glissante) et peut accueillir des caches ; sans
Redis, le rate limiting se fait en mémoire du processus.

**Pourquoi pas Redis pour la file ou le pub/sub.** Un seul système à sauvegarder et à
restaurer, aucune fenêtre d'incohérence entre l'insertion d'un job et sa notification
(`NOTIFY` est transactionnel), et un hôte de 4 Go peut couper Redis sans perte de fonction.

**Conséquences.** Aucun job ni événement perdu si Redis redémarre ; Redis est présent dans
Compose (mot de passe, sans persistance, 128 Mo LRU) mais désactivable. Vérifié par
`crates/jobs/tests/pg.rs` (`worker_loop_processes_and_stops_gracefully`,
`interrupted_job_is_recovered_without_resubmission`) et `crates/api/src/ratelimit.rs`.

## ADR-003 — Authentification BFF + jetons Bearer pour l'API externe

**Contexte.** CDC02 §4 : Authorization Code + PKCE, client confidentiel côté backend (BFF),
cookie HttpOnly/Secure/SameSite, CSRF, pas de jeton en localStorage, aucune gestion de mot de
passe en Rust. F13/F14 exigent une API authentifiée pour d'autres applications.

**Décision.**
- Navigateur : le backend Rust réalise le flux OIDC (crate `openidconnect`), avec PKCE et
  client confidentiel. La session est stockée côté serveur (table `web_sessions`, identifiant
  aléatoire de 256 bits, seul le hash SHA-256 est stocké) et référencée par un cookie
  `__Host-studio_session` (HttpOnly, Secure hors dev, SameSite=Lax). Les requêtes mutantes exigent
  l'en-tête `X-CSRF-Token` égal au jeton de session (double soumission liée à la session).
- API machine (F13/F14, automatisations) : jeton Bearer JWT émis par Keycloak (client
  `studio-api` en *client credentials* ou jeton utilisateur), validé par le backend : signature
  JWKS, `iss`, `aud`, `exp`, `nbf`.
- MFA, réinitialisation de mot de passe, verrouillage après échecs (brute-force detection),
  journal des événements de connexion : délégués à Keycloak (realm importable).

**Conséquences.** Aucun secret OIDC côté navigateur ; l'API reste utilisable par scripts via
Keycloak sans authentification maison.

## ADR-004 — SQLx en requêtes vérifiées à l'exécution

**Contexte.** Les macros `query!` de SQLx exigent une base au build ou un cache `.sqlx`.

**Décision.** Utiliser `sqlx::query`/`query_as` avec `FromRow` ; les requêtes sont couvertes par
des tests d'intégration sur un vrai PostgreSQL (Compose ou service CI). Migrations SQL
versionnées dans `migrations/` et exécutées par `studio migrate` (et au démarrage en dev).

**Conséquences.** Build sans base ; la sécurité de typage repose sur les tests d'intégration.

## ADR-005 — Montants en micro-unités entières et devises explicites

**Décision.** Tout montant est un `i64` en micro-unités (1 USD = 1 000 000) accompagné d'un code
ISO 4217. Les budgets sont exprimés dans la devise de référence (`BUDGET_CURRENCY`, EUR par
défaut) ; la conversion utilise la table `fx_rates`, modifiable sans redéploiement. Le ledger
distingue `estimated`, `reserved`, `actual`, `pending_confirmation`, `released`.

## ADR-006 — Contrat fournisseur unique et statut de maturité

**Décision.** Trait `Provider` (capabilities, estimate, submit, status, cancel, fetch_result,
actual_cost). Chaque fournisseur a son adaptateur ; la logique métier ne manipule que le
contrat. Chaque fournisseur porte une **maturité** : `simulated` (mock), `integrated`
(adaptateur testé contre un serveur simulé reproduisant l'API documentée), `validated` (appel
réel réussi, date et preuve consignées). Les modèles Kling, Veo et Seedance sont d'abord
accessibles via les agrégateurs fal.ai et Replicate (un adaptateur générique par agrégateur,
les modèles étant des entrées du catalogue) ; un adaptateur direct pourra être ajouté sans
changer la logique métier.

## ADR-007 — Abstraction de stockage `object_store`

**Décision.** Crate `object_store` (Apache Arrow, maintenu) : système de fichiers local en dev,
S3 compatible en semi-production, URLs pré-signées pour les échanges avec RunPod. Les URLs
servies au navigateur passent par l'API (contrôle de propriétaire) avec jeton temporaire signé
HMAC pour la lecture vidéo.

## ADR-008 — FFmpeg en processus externe

**Décision.** Le rendu appelle `ffmpeg`/`ffprobe` en sous-processus avec arguments construits
(jamais de shell), délai maximal, priorité réduite, et un seul rendu simultané par défaut
(`RENDER_CONCURRENCY=1`). Pas de bindings `libav*` (complexité, licences, portabilité).

## ADR-009 — Frontend

**Décision.** React 19 + TypeScript + Vite, React Router, TanStack Query (cache et états des
requêtes), i18next (français par défaut, clés prêtes pour d'autres langues), Tailwind CSS v4,
icônes lucide-react. Aucune donnée d'authentification dans le stockage du navigateur.

## ADR-010 — Mono-utilisateur aujourd'hui, multi-utilisateur demain (contradiction MIS/CDC01)

**Contexte.** CDC01 §2 : un seul administrateur, multi-utilisateur hors périmètre initial.
MIS §3 : l'architecture doit permettre l'évolution multi-utilisateur.

**Décision.** Chaque ressource porte `owner_id` et toutes les requêtes filtrent par
propriétaire (test T01 « pas d'accès à un projet étranger »). Rôles Keycloak `admin`,
`operator`, `viewer`. Pas de facturation ni d'organisation multi-tenant dans le périmètre.

**Comptes de service (API externe, F13/F14).** Un client Keycloak à identifiants
(`studio-integration`) obtient un jeton Bearer d'audience `studio-api`. Son utilisateur local
(`is_service`) agit pour le compte de `users.acts_for` s'il est renseigné, sinon pour le
premier administrateur humain : les jobs créés par l'API apparaissent dans l'interface de
l'administrateur. Le passage au multi-utilisateur consistera à renseigner `acts_for`
explicitement (une intégration par propriétaire).

## ADR-011 — Publication jamais automatique par défaut (contradiction apparente MIS/CDC01)

**Contexte.** MIS §6 demande la programmation des publications ; CDC01 §2 interdit la
publication automatique par défaut et exige une validation humaine du rendu et des droits.

**Décision.** Une publication suit `draft → approved → scheduled → published|failed`, ou
`exported` (export manuel). Le passage à `approved` exige une action humaine avec case
« droits vérifiés » et divulgation IA/affiliation. Le connecteur de publication par réseau est
désactivé tant que les accès API officiels ne sont pas fournis ; le repli est l'export manuel
(fichier + légende + rappel calendrier).

## ADR-012 — Temps réel par SSE

**Décision.** `GET /api/v1/events` (Server-Sent Events) diffuse les changements d'état et de
progression des jobs, alimenté par Redis pub/sub ou, à défaut, par lecture périodique de
`job_events`. Les clients peuvent toujours faire du polling sur `GET /v1/jobs/{id}`.

## ADR-013 — Catalogue et tarifs en base, initialisés depuis un fichier

**Décision.** `config/catalog.yaml` décrit fournisseurs et modèles (capacités, licence, tarif,
GPU). `studio seed` l'importe sans écraser les modifications faites dans l'interface
(upsert sur clé naturelle, champs tarifaires modifiés manuellement conservés). Les tarifs sont
modifiables depuis le catalogue (MIS §11 : sans redéploiement).

## ADR-014 — Budget : réservation atomique et confirmation

**Décision.** À la création d'un job : estimation → verrou consultatif PostgreSQL par
propriétaire → somme (réel + réservé) du mois et du projet → refus `budget_exceeded` si
dépassement → sinon écriture d'une réservation dans `cost_ledger` dans la même transaction que
le job. Si l'estimation dépasse `CONFIRM_THRESHOLD`, le job est créé en
`awaiting_confirmation` et n'est exécuté qu'après `POST /jobs/{id}/confirm`. À la fin, la
réservation est libérée et remplacée par le coût réel (ou `pending_confirmation` si le
fournisseur ne le donne pas immédiatement). Alerte à 70 %.

## ADR-015 — Mode local

**Décision.** Mode local = Ollama (LLM, facultatif, via `OLLAMA_URL`), espeak-ng (TTS
français léger, qualité limitée mais réelle et gratuite), FFmpeg (montage, sous-titres,
recadrage, mise à l'échelle classique, incrustation chroma). Le détourage IA et l'upscale IA
passent par RunPod ou une API (pas de GPU local requis).

## ADR-016 — Simulateurs produisant de vrais médias

**Décision.** Le fournisseur `mock` génère de vrais fichiers (PNG, WAV, MP4 via FFmpeg,
texte déterministe) pour que la chaîne complète (montage, export, ffprobe) soit testable sans
dépense. Il accepte une injection de pannes (`timeout`, `429`, `5xx`, crash) pour la recette
T05. Ses sorties sont marquées `simulated` partout dans l'interface.

## ADR-017 — Workers RunPod par famille de modèles

**Décision.** `workers/runpod/{image,voice,video,lipsync,transcribe}` : un handler Python par
famille, entrée JSON validée (pydantic), médias récupérés par URL pré-signée et sorties
téléversées par URL pré-signée PUT (aucune clé de stockage dans le worker). Images CUDA
`linux/amd64` versionnées ; endpoints Serverless Flex avec 0 worker actif. Les tests unitaires
remplacent l'inférence par un backend factice (pas de GPU en CI).

## ADR-018 — Versions des dépendances

Versions vérifiées le 2026-12-01 sur crates.io / npm (dernières stables) : axum 0.8, tokio 1.x,
sqlx 0.9, reqwest 0.13, openidconnect 4, jsonwebtoken 10+, object_store 0.14, redis
(client stable), React 19, Vite 8, TanStack Query 5, Tailwind 4, Playwright 1.63 (épinglé sur la version dont les navigateurs sont préinstallés dans l'environnement de développement ; la CI installe les siens). TypeScript : la
série 7 (compilateur natif) est récente ; on retient TypeScript 5.9 tant que l'outillage
(typescript-eslint) n'est pas compatible — à réévaluer.

## ADR-019 — Image unique, Compose en trois surcouches, Keycloak sous `/auth`

**Décision.** Une seule image `studio` (interface statique + binaire + FFmpeg + espeak-ng,
utilisateur non root 10001) sert l'API, les workers et les migrations. `compose.yaml` décrit
la pile commune ; `compose.dev.yaml`, `compose.semiprod.yaml` et `compose.test.yaml` règlent
les différences (Keycloak `start-dev`, ports locaux, configuration stricte, base jetable).
Caddy expose un **seul nom d'hôte** : l'application à la racine et Keycloak sous `/auth`
(console d'administration limitée au réseau local). Un seul certificat, pas de DNS à créer
pour un sous-domaine sur le réseau local ; le passage à `auth.<domaine>` (CDC03 §3) ne
demande que `KC_HOSTNAME` et un bloc Caddy.

**Construction multi-architecture.** Native sur chaque architecture (runners GitHub amd64 et
arm64, ou `docker compose build` directement sur le Mac mini), sans émulation QEMU : la
compilation Rust sous émulation est trop lente pour être utile.

## ADR-020 — Sauvegardes chiffrées par phrase de passe locale

**Décision.** `scripts/backup.sh` produit une archive unique (dump PostgreSQL du studio et de
Keycloak au format personnalisé, médias, empreintes SHA-256, manifeste) chiffrée par
`openssl enc -aes-256-cbc -pbkdf2 -iter 200000` avec une phrase de passe stockée hors du
dépôt. `scripts/restore.sh` vérifie les empreintes avant toute écriture et demande une
confirmation écrite. Restauration testée de bout en bout (voir TESTING.md § Sauvegarde).
Le transfert hors hôte (disque externe, NAS, stockage objet) reste au choix de l'utilisateur
car il implique un accès externe ou une dépense.

## ADR-021 — Clonage vocal sans état sur RunPod

**Décision.** Les workers RunPod sont sans état : le clonage « zero-shot » (F5-TTS) valide
l'échantillon et renvoie un identifiant dérivé de son empreinte ; à chaque synthèse, le
studio transmet l'échantillon consenti de la voix (`voices.sample_asset_id`, consentement
`granted`) comme référence audio par URL signée. Aucune voix n'est conservée chez RunPod ;
révoquer le consentement bloque immédiatement toute nouvelle synthèse.
