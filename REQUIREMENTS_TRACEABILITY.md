# Matrice de traçabilité des exigences

Sources :
- **CDC01** `docs/specs/01_CDC_Fonctionnel_et_recette.md`
- **CDC02** `docs/specs/02_CDC_Architecture_technique.md`
- **CDC03** `docs/specs/03_CDC_Deploiement_semi_production.md`
- **MIS** mission de développement (message initial du projet, résumé dans `docs/MISSION.md`)

Légende des statuts :

| Statut | Signification |
|---|---|
| ⬜ À faire | Rien n'est implémenté |
| 🟨 En cours | Implémentation partielle |
| 🟦 Implémenté | Code présent, testé automatiquement (hors réseau, fournisseurs simulés) |
| 🟩 Validé réel | Vérifié avec un vrai fournisseur / environnement cible |
| ⏸ Différé | Reporté explicitement (justification dans `DECISIONS.md`) |
| 🔒 Externe | Nécessite un accès, une dépense ou une autorisation de l'utilisateur |

Pour les fournisseurs IA, on distingue en plus **simulé** (mock), **intégré** (adaptateur
écrit et testé contre un serveur simulé reproduisant l'API officielle) et **validé** (appel
réel réussi). Aucun fournisseur n'est déclaré validé sans appel réel.

> La colonne « Tests » référence les tests automatisés. Mise à jour à chaque fin de phase.

## 1. Cadrage (CDC01 §2, §3)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| CAD-01 | Usage initial mono-administrateur, plusieurs marques et projets ; architecture prête pour le multi-utilisateur | CDC01 §2, MIS §3 | `owner_id` sur toutes les ressources, contrôle par propriétaire | | ⬜ |
| CAD-02 | Accès authentifié Keycloak | CDC01 §2 | | | ⬜ |
| CAD-03 | Interface responsive en français, i18n prête | CDC01 §2, MIS §12 | | | ⬜ |
| CAD-04 | Navigation clavier, contrastes lisibles, états de traitement explicites | CDC01 §2 | | | ⬜ |
| CAD-05 | Production depuis brief, script, avatar ou produit ; correction manuelle à chaque étape | CDC01 §2 | | | ⬜ |
| CAD-06 | Pas de publication automatique par défaut ; validation humaine du rendu et des droits | CDC01 §2 | | | ⬜ |
| CAD-07 | Pas de promesse de parité Arcads avant benchmark | CDC01 §2 | Statuts simulé/intégré/validé, rapport benchmark | | ⬜ |
| PRI-P0 | Chaîne script → avatar → voix → vidéo → montage → export ; auth, coûts, historique, ≥1 moteur distant | CDC01 §3 | | | ⬜ |
| PRI-P1 | 16 fonctions, modèles alternatifs, produits, formats, montage enrichi, API interne | CDC01 §3 | | | ⬜ |
| PRI-P2 | Calendrier, publication, A/B, statistiques, vidéo avancée, optimisation continue | CDC01 §3 | | | ⬜ |

## 2. Fonctions Arcads F01–F16 (CDC01 §4, MIS §6)

| ID | Fonction | Résultat observable attendu | Prio | Implémentation | Tests | Statut |
|---|---|---|---|---|---|---|
| F01 | AI UGC Generator | Pub face caméra style créateur depuis un brief | P0 | | | ⬜ |
| F02 | AI Avatars | Créer/importer un avatar, conserver ses références visuelles | P0 | | | ⬜ |
| F03 | Text to Speech | Audio français depuis un texte avec choix de voix | P0 | | | ⬜ |
| F04 | AI Facebook Ad Generator | Export adapté à un placement Facebook | P1 | | | ⬜ |
| F05 | AI TikTok Ad Generator | Export vertical avec accroche et CTA | P1 | | | ⬜ |
| F06 | AI Lip-sync | Aligner les lèvres sur un audio ; aperçu et contrôle | P0 | | | ⬜ |
| F07 | AI Product Video Generator | Présentation produit depuis références ; vérification produit | P1 | | | ⬜ |
| F08 | AI Actors | Bibliothèque d'acteurs, voix associées, réutilisation | P0 | | | ⬜ |
| F09 | AI Ads | Variantes selon cible, angle, offre | P1 | | | ⬜ |
| F10 | AI Ad Video Generator | Pub complète avec audio, titres, CTA | P0 | | | ⬜ |
| F11 | AI Shorts Generator | Vidéos courtes verticales | P1 | | | ⬜ |
| F12 | AI Content Generator | Scripts, accroches, descriptions, scénarios | P0 | | | ⬜ |
| F13 | AI Video API | API authentifiée de création et suivi des jobs vidéo | P1 | | | ⬜ |
| F14 | Lip Sync API | API authentifiée lip-sync | P1 | | | ⬜ |
| F15 | AI for Affiliate | Contenu affilié avec divulgation et CTA | P1 | | | ⬜ |
| F16 | Talking AI Avatar | Portrait parlant depuis voix ou script | P0 | | | ⬜ |

## 3. Modules (CDC01 §5, MIS §7)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| MC-01 | Brief : marque, audience, plateforme, durée, ton, accroche, bénéfices, CTA | CDC01 §5 | | | ⬜ |
| MC-02 | Variantes et édition de scripts ; scripts versionnés | CDC01 §5 | | | ⬜ |
| MC-03 | Accroches optimisées réseaux sociaux, storytelling, scénarios | MIS §6-7 | | | ⬜ |
| MC-04 | Stratégie de communication / suggestions de thèmes | MIS §7, CDC01 §6 | | | ⬜ |
| MP-01 | Galerie de portraits, références face/profil | CDC01 §5 | | | ⬜ |
| MP-02 | Identité persistante (cohérence physique), prompts, versions | CDC01 §5, MIS §6 | | | ⬜ |
| MP-03 | Association voix, droits et consentements | CDC01 §5 | | | ⬜ |
| MA-01 | TTS français : débit, pauses, prononciation, émotions si dispo | CDC01 §5 | | | ⬜ |
| MA-02 | Import audio, musique et bruitages sous licence, mixage | CDC01 §5 | | | ⬜ |
| MA-03 | Clonage vocal autorisé (consentement obligatoire) | MIS §7, CDC01 §6 | | | ⬜ |
| MA-04 | Traduction et doublage | MIS §6 | | | ⬜ |
| MV-01 | Image-to-video, text-to-video | CDC01 §5 | | | ⬜ |
| MV-02 | Avatar parlant, lip-sync | CDC01 §5 | | | ⬜ |
| MV-03 | Plans complémentaires (B-roll), plans produit | CDC01 §5 | | | ⬜ |
| MV-04 | Choix durée/résolution ; prévisualisation | CDC01 §5 | | | ⬜ |
| MV-05 | Upscale, suppression d'arrière-plan | MIS §6, CDC01 §6 | | | ⬜ |
| MM-01 | Timeline simple, découpe, ordre des plans, recadrage | CDC01 §5 | | | ⬜ |
| MM-02 | Transitions, overlays, logo, motion design | CDC01 §5, MIS §6 | | | ⬜ |
| MM-03 | Sous-titres éditables (SRT + incrustés) | CDC01 §5 | | | ⬜ |
| MM-04 | Musique, mixage, export multiformat | CDC01 §5 | | | ⬜ |
| MAD-01 | Modèles UGC, Facebook, Instagram, TikTok, Shorts, affiliation | CDC01 §5 | | | ⬜ |
| MAD-02 | Variantes d'accroche, CTA, format ; lots de production | CDC01 §5 | | | ⬜ |
| MAD-03 | Campagnes | MIS §7 | | | ⬜ |
| MO-01 | Catalogue des modèles | CDC01 §5 | | | ⬜ |
| MO-02 | Estimation des dépenses, choix manuel/auto | CDC01 §5 | | | ⬜ |
| MO-03 | Tests comparatifs, files d'attente, erreurs et reprise | CDC01 §5 | | | ⬜ |
| MAPI-01 | Routes création, consultation, annulation, export | CDC01 §5 | | | ⬜ |
| MAPI-02 | Contrôle d'accès, quotas, documentation OpenAPI | CDC01 §5 | | | ⬜ |
| PARC-01 | Parcours nominal 8 étapes (projet → brief → script → acteur/voix/moteurs → coût → génération → montage → export/programmation) | CDC01 §5 | | | ⬜ |
| FMT-01 | MP4 H.264/AAC 1080×1920 par défaut ; 1:1, 16:9 ; 25/30 i/s ; 60 si nécessaire | CDC01 §5 | | | ⬜ |
| FMT-02 | SRT et incrustés ; PNG/JPEG/WebP ; WAV/MP3 | CDC01 §5 | | | ⬜ |
| FMT-03 | 15–60 s ; séquences plus longues par assemblage | CDC01 §5 | | | ⬜ |

## 4. Automatisation, marketing (CDC01 §6, MIS §6, §16 Phase 7)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| AU-01 | Calendrier hebdo/mensuel ; suggestions thèmes/accroches/textes | CDC01 §6 | | | ⬜ |
| AU-02 | Préparation de lots multi-plateformes | CDC01 §6 | | | ⬜ |
| AU-03 | Publication/statistiques via API officielles seulement ; export manuel de repli | CDC01 §6 | | | ⬜ |
| AU-04 | Variantes A/B, attribution ; distinction organique / payant / qualité intrinsèque | CDC01 §6 | | | ⬜ |
| AU-05 | Traduction + lip-sync, clonage autorisé, détourage, upscale, variation de cadrage, série — qualifiées par modèle | CDC01 §6 | | | ⬜ |
| AU-06 | Programmation des publications (après validation humaine) | MIS §6 | | | ⬜ |
| AU-07 | Analyse des performances quand les plateformes fournissent les données | MIS §6 | | | ⬜ |

## 5. Moteur de décision / orchestrateur (CDC01 §6, MIS §9)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| OR-01 | Catalogue : fournisseur, modèle, version, capacités, formats, langues, licence, tarif, GPU, temps moyen, taux de réussite, score, disponibilité, historique | CDC01 §6, MIS §9 | | | ⬜ |
| OR-02 | Benchmarks sur mêmes entrées, répétitions, échantillons distincts, mêmes contraintes ; conserver résultats, coût des échecs, temps réels | CDC01 §6 | | | ⬜ |
| OR-03 | Grille vidéo avatar : identité 30 %, mouvements 25 %, lip-sync 25 %, brief/artefacts 20 % | CDC01 §6 | | | ⬜ |
| OR-04 | Score /100 auto + notation humaine à l'aveugle ; seuil 75 ; rejet bloquant (identité, droits, inutilisable) | CDC01 §6 | | | ⬜ |
| OR-05 | Grilles spécifiques voix, image, plan produit | CDC01 §6 | | | ⬜ |
| OR-06 | Modes économique / équilibré / qualité max / manuel | CDC01 §6, MIS §9 | | | ⬜ |
| OR-07 | Modèle inconnu : jamais promu automatiquement sans échantillons suffisants | CDC01 §6 | | | ⬜ |
| OR-08 | Choix dynamique local / RunPod / API ; fournisseurs indisponibles ; budget ; replis | MIS §9 | | | ⬜ |
| OR-09 | Benchmark payant soumis à limite budgétaire explicite | MIS §9 | | | ⬜ |
| OR-10 | Critères : photoréalisme, cohérence, mouvements, lip-sync, audio, consignes, résolution, temps, échec, coût par production exploitable | MIS §9 | | | ⬜ |

## 6. Finances (CDC01 §6, CDC03 §4, MIS §11)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| FI-01 | Estimation avant validation de chaque génération | CDC01 §6, MIS §11 | | | ⬜ |
| FI-02 | Plafond par job et par mois ; budget par projet | CDC01 §6, MIS §11 | | | ⬜ |
| FI-03 | Réservation budgétaire atomique | CDC01 §6 | | | ⬜ |
| FI-04 | Historique par fournisseur, devise, taux de change ; rapprochement factures | CDC01 §6 | | | ⬜ |
| FI-05 | Régénérations, tests, erreurs facturables inclus | CDC01 §6 | | | ⬜ |
| FI-06 | Aucun repli plus coûteux sans autorisation ou plafond préapprouvé | CDC01 §6 | | | ⬜ |
| FI-07 | Ventilation fournisseur / modèle / projet / type de production ; GPU RunPod | MIS §11 | | | ⬜ |
| FI-08 | Distinction estimé / réel / à confirmer | MIS §11 | | | ⬜ |
| FI-09 | Confirmation explicite au-delà d'un seuil configurable | MIS §11 | | | ⬜ |
| FI-10 | Tarifs modifiables sans redéploiement | MIS §11 | | | ⬜ |
| FI-11 | Alerte à 70 %, blocage à 100 % des dépenses estimées réservées ; budget de tests distinct | CDC03 §4 | | | ⬜ |
| FI-12 | Coût par vidéo exploitable = dépenses totales / vidéos acceptées | CDC03 §4 | | | ⬜ |

## 7. Architecture (CDC02, MIS §4, §13)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| AR-01 | Rust/Axum/Tokio, monolithe modulaire, modules extractibles | CDC02 §1 | | | ⬜ |
| AR-02 | React/TypeScript/Vite | CDC02 §1 | | | ⬜ |
| AR-03 | PostgreSQL + SQLx, migrations | CDC02 §1 | | | ⬜ |
| AR-04 | Redis (cache, coordination, tâches) — PG fait foi | CDC02 §1, MIS §4 | Voir ADR-002 | | ⬜ |
| AR-05 | FFmpeg/FFprobe worker séparé | CDC02 §1 | | | ⬜ |
| AR-06 | Workers Python/PyTorch/CUDA RunPod par famille | CDC02 §1,§3 | | | ⬜ |
| AR-07 | Caddy + Docker Compose ; réseau interne | CDC02 §1 | | | ⬜ |
| AR-08 | Stockage local puis S3 ; URLs temporaires ; rétention | CDC02 §1, MIS §13 | | | ⬜ |
| AR-09 | Monorepo apps/web, crates/*, workers/runpod/*, infra/*, migrations, tests, docs ; ADR | CDC02 §2 | | | ⬜ |
| AR-10 | Modèle de données : users, brands, projects, scripts, actors, voices, assets, model_versions, provider_configs, jobs, job_attempts, renders, cost_ledger, benchmarks, publications, audit_events | CDC02 §2 | | | ⬜ |
| AR-11 | UUID, timestamps UTC, statut, propriété, traçabilité modèle/version/seed/prompt/paramètres | CDC02 §2 | | | ⬜ |
| AR-12 | Secrets hors DB ou chiffrés avec clé externe | CDC02 §2 | | | ⬜ |
| API-01 | POST /v1/jobs (type, inputs, contraintes, plafond, idempotence) ; GET /v1/jobs/{id} ; POST /v1/jobs/{id}/cancel ; GET /v1/assets/{id} ; POST /v1/benchmarks | CDC02 §2 | | | ⬜ |
| API-02 | États queued, running, waiting_provider, succeeded, failed, canceled ; 202 + id ; polling ou SSE | CDC02 §2 | | | ⬜ |
| API-03 | File PG (outbox), SKIP LOCKED, leases, heartbeat, retries bornés backoff+jitter ; déduplication callbacks/soumissions ; vérifier statut fournisseur avant relance | CDC02 §2 | | | ⬜ |
| API-04 | Adapter Provider : capabilities, estimate, submit, status, cancel, fetch_result, actual_cost ; timeouts, circuit breaker, quotas, validation URL/schémas, erreurs normalisées | CDC02 §2 | | | ⬜ |
| AR-13 | Files : priorités, limitation de concurrence, reprise, idempotence, nettoyage temporaires, historique, métadonnées, progression | MIS §13 | | | ⬜ |
| AR-14 | Aucune perte de projet/tâche au redémarrage | MIS §13 | | | ⬜ |
| PO-01 | Builds linux/arm64 + linux/amd64 ; CUDA amd64 | CDC02 §2, MIS §5 | | | ⬜ |
| AI-01 | Mode local (Ollama facultatif, traitements légers) | MIS §8A | | | ⬜ |
| AI-02 | RunPod Serverless : déploiement conteneurs, endpoints, run, suivi, résultats, erreurs/retries, annulation, temps GPU, coût, versions, ressources GPU, limites, stockage modèles, workers actifs = 0 | MIS §8B, CDC02 §3 | | | ⬜ |
| AI-03 | Adaptateurs indépendants : OpenAI, ElevenLabs, fal.ai, HeyGen, Kling, Veo, Seedance, Replicate… ; ajout/remplacement/désactivation sans impact | MIS §8C | | | ⬜ |
| AI-04 | Analyse licences, matériel, capacités, restrictions (FLUX, ComfyUI, Wan, InfiniteTalk, MuseTalk, Chatterbox, Whisper…) | MIS §8B, CDC02 §3 | `docs/MODELS.md` | | ⬜ |
| AI-05 | Handlers RunPod : JSON validé, liens signés, sorties stockage privé, health checks, tests unitaires, images versionnées | CDC02 §3 | | | ⬜ |

## 8. Sécurité (CDC02 §4, MIS §10)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| SE-01 | Keycloak séparé, base logique dédiée, utilisateur distinct, realm, rôles admin/operator, inscription désactivée | CDC02 §4 | | | ⬜ |
| SE-02 | MFA TOTP/WebAuthn ; réinitialisation mot de passe ; récupération admin documentée | CDC02 §4, MIS §10 | | | ⬜ |
| SE-03 | Authorization Code + PKCE, BFF confidentiel, cookie HttpOnly/Secure/SameSite, CSRF | CDC02 §4 | | | ⬜ |
| SE-04 | Validation issuer, audience, signature JWKS, expiration ; autorisation par ressource | CDC02 §4 | | | ⬜ |
| SE-05 | Aucun mot de passe géré par Rust ; pas de jeton longue durée en localStorage | CDC02 §4 | | | ⬜ |
| SE-06 | Limitation des tentatives de connexion ; journal des événements de sécurité | MIS §10 | | | ⬜ |
| SE-07 | Secrets hors Git/front/images/logs ; rotation ; clés dev/prod distinctes | CDC02 §4, MIS §10 | | | ⬜ |
| SE-08 | Contrôle MIME réel, taille, durée ; antivirus si uploads externes | CDC02 §4 | | | ⬜ |
| SE-09 | Validation des URLs fournisseurs (anti-SSRF) ; isolation/limites worker FFmpeg | CDC02 §4 | | | ⬜ |
| SE-10 | CORS restrictif, rate limit, audit, limites de concurrence et budget | CDC02 §4 | | | ⬜ |
| SE-11 | Droits image/voix/musique, consentements, divulgation IA et affiliation | CDC02 §4 | | | ⬜ |
| SE-12 | Conservation/suppression, export des données, sauvegardes chiffrées, logs sans données sensibles | CDC02 §4, CDC01 T09 | | | ⬜ |
| SE-13 | Webhooks protégés (signature / confirmation par polling) | MIS §10, CDC02 §3 | | | ⬜ |

## 9. Environnement et qualité (CDC02 §5, MIS §5, §14)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| EN-01 | Docker Compose reproductible, démarrage simplifié | MIS §5, CDC02 §5 | | | ⬜ |
| EN-02 | Configs dev / test / semi-production distinctes | MIS §5 | | | ⬜ |
| EN-03 | Simulation des API commerciales et RunPod ; aucun appel payant en test ; pas de GPU local requis | MIS §5 | | | ⬜ |
| EN-04 | Migration vers serveur Linux sans modification majeure | MIS §5 | | | ⬜ |
| QA-01 | CI : fmt, clippy, tests Rust ; lint/typecheck/tests front ; tests Python ; intégration Compose ; scans dépendances/images/secrets ; build multiarch | CDC02 §5 | | | ⬜ |
| QA-02 | Tests unitaires, intégration, E2E Playwright, API, sécurité, permissions, performance, migrations, jobs asynchrones, mocks, reprise | MIS §14 | | | ⬜ |
| QA-03 | Tests payants séparés, explicitement activés, plafonnés | MIS §14, CDC02 §5 | | | ⬜ |
| QA-04 | Logs structurés, métriques par job et fournisseur ; OpenAPI | CDC02 §5 | | | ⬜ |

## 10. Recette (CDC01 §7)

| ID | Test | Implémentation du test | Statut |
|---|---|---|---|
| T01 | Auth : connexion, expiration, déconnexion, refus sans droits, pas d'accès projet étranger | | ⬜ |
| T02 | Chaîne P0 : 3 briefs → 3 vidéos 15–30 s, lecture OK, A/V synchronisés | | ⬜ |
| T03 | Même acteur sur 3 vidéos ; voix FR compréhensible ; référence + consentement | | ⬜ |
| T04 | FFprobe : codec, résolution, durée ; sous-titres éditables ; pas de coupure | | ⬜ |
| T05 | Timeout, 429, 5xx, interruption worker → reprise ou erreur claire sans double facturation | | ⬜ |
| T06 | Plafond bloquant ; coûts estimé/réel ; anomalie de facturation détectable | | ⬜ |
| T07 | ≥2 modèles admissibles par tâche critique comparés ; résultats et justification | | ⬜ |
| T08 | F01–F16 individuellement ; exports et API ; extensions différées listées | | ⬜ |
| T09 | Secrets absents des logs, fichiers privés, export/suppression, restauration testée | | ⬜ |
| T10 | 2 jobs distants simultanés + 1 montage local ; mobile utilisable ; pas d'OOM | | ⬜ |

## 11. Déploiement semi-production (CDC03, MIS Phase 9)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| DP-01 | Hôte unique : Caddy HTTPS, Keycloak sous-domaine, réseau privé, aucun port DB/Redis public | CDC03 §3 | | | ⬜ |
| DP-02 | Limites mémoire par service ; 1 rendu simultané ; Redis désactivable | CDC03 §3 | | | ⬜ |
| DP-03 | Rétention : brouillons 30 j, intermédiaires 7 j, exports sur décision ; seuils disque 70/85 % ; nettoyage des temporaires uniquement | CDC03 §3 | | | ⬜ |
| DP-04 | Sauvegarde DB + realm + médias ; quotidienne, chiffrée, hors hôte ; rotation ; restauration testée ; RPO 24 h / RTO 4 h | CDC03 §3,§5 | | | ⬜ |
| DP-05 | RunPod Flex, 0 worker actif, volume réseau seulement si utile | CDC03 §4 | | | ⬜ |
| DP-06 | Procédure de mise en service, smoke test, go/no-go | CDC03 §5 | | | ⬜ |
| DP-07 | Monitoring/alertes CPU/RAM/disque, jobs bloqués, coûts, expiration TLS | CDC03 §5 | | | ⬜ |
| DP-08 | Mises à jour : sauvegarde avant migration, version épinglée, retour arrière | CDC03 §5 | | | ⬜ |
| DP-09 | Pas de Kubernetes ; seuils d'évolution VPS documentés | CDC03 §5 | | | ⬜ |
| DP-10 | Aucun hébergement payant ni déploiement distant sans autorisation | MIS §16 | Règle permanente (`CLAUDE.md`) | | 🟦 |
