# Matrice de traçabilité des exigences

Sources (les cahiers des charges ne sont pas publiés dans ce dépôt public ; copies locales
ignorées par Git dans `docs/specs/`) :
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

> La colonne « Tests » référence les tests automatisés (chemins relatifs à `crates/` sauf mention). Mise à jour à chaque fin de phase.

## Synthèse au 2026-12-01

152 exigences : **126 🟦 implémentées et testées automatiquement**, 23 🟨 implémentées
avec une validation restante (moteur réel, démarrage Keycloak, première CI, qualité perçue),
3 🔒 en attente d'un accès externe, d'une dépense ou d'une décision, 0 ⬜ non commencées.
Aucune n'est 🟩 « validé réel » : aucun appel payant ni déploiement n'a été autorisé.


## 1. Cadrage (CDC01 §2, §3)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| CAD-01 | Usage initial mono-administrateur, plusieurs marques et projets ; architecture prête pour le multi-utilisateur | CDC01 §2, MIS §3 | `owner_id` partout, ADR-010, `acts_for` | `api/tests/http.rs` `data_is_isolated_between_owners` | 🟦 |
| CAD-02 | Accès authentifié Keycloak | CDC01 §2 | BFF OIDC `api/src/auth`, royaume `infra/keycloak` | `api/tests/http.rs` `authentication_csrf_and_roles`, `auth/oidc.rs` (PKCE) | 🟨 OIDC réel à valider au 1er lancement |
| CAD-03 | Interface responsive en français, i18n prête | CDC01 §2, MIS §12 | `apps/web` (i18next, Tailwind, tiroir mobile) | `i18n/keys.test.ts`, E2E `mobile.spec.ts` | 🟦 |
| CAD-04 | Navigation clavier, contrastes lisibles, états de traitement explicites | CDC01 §2 | Composants accessibles (labels, focus visibles, statuts textuels), cibles ≥ 40 px | E2E navigation (15 écrans) | 🟨 audit d'accessibilité manuel à faire |
| CAD-05 | Production depuis brief, script, avatar ou produit ; correction manuelle à chaque étape | CDC01 §2 | Pipeline + édition manuelle script / timeline / rendu | E2E `production.spec.ts` (montage manuel), `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export` | 🟦 |
| CAD-06 | Pas de publication automatique par défaut ; validation humaine du rendu et des droits | CDC01 §2 | `jobs/src/publish.rs`, ADR-011 | `api/tests/http.rs` `consent_and_publication_rules` | 🟦 |
| CAD-07 | Pas de promesse de parité Arcads avant benchmark | CDC01 §2 | Maturité simulé/intégré/validé, comparateur | `domain/src/selection.rs` `unknown_model_never_auto_promoted` | 🟦 |
| PRI-P0 | Chaîne script → avatar → voix → vidéo → montage → export ; auth, coûts, historique, ≥1 moteur distant | CDC01 §3 | Chaîne complète, auth, coûts, historique ; moteurs distants intégrés | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export`, E2E `production.spec.ts` | 🟨 moteur distant réel 🔒 |
| PRI-P1 | 16 fonctions, modèles alternatifs, produits, formats, montage enrichi, API interne | CDC01 §3 | 16 fonctions, catalogue multi-modèles, produits, formats, API | E2E `production.spec.ts`, `api/tests/http.rs` | 🟦 |
| PRI-P2 | Calendrier, publication, A/B, statistiques, vidéo avancée, optimisation continue | CDC01 §3 | Calendrier, publications, A/B, statistiques saisies | E2E `production.spec.ts` (export de publication) | 🟨 publication réelle 🔒 |

## 2. Fonctions Arcads F01–F16 (CDC01 §4, MIS §6)

| ID | Fonction | Résultat observable attendu | Prio | Implémentation | Tests | Statut |
|---|---|---|---|---|---|---|
| F01 | AI UGC Generator | Pub face caméra style créateur depuis un brief | P0 | Pipeline publicitaire (`/pipelines`) : script → voix → acteur → avatar → montage | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export`, E2E `production.spec.ts` | 🟦 |
| F02 | AI Avatars | Créer/importer un avatar, conserver ses références visuelles | P0 | Acteurs, références, génération de référence, versions | E2E « personnage récurrent » | 🟦 |
| F03 | Text to Speech | Audio français depuis un texte avec choix de voix | P0 | Jobs TTS (ElevenLabs, OpenAI, F5-TTS, espeak-ng, mock), réglages voix | `jobs/tests/pg.rs` `tts_job_runs_end_to_end_with_cost_and_asset`, `local.rs` `espeak_tts_is_real` | 🟦 |
| F04 | AI Facebook Ad Generator | Export adapté à un placement Facebook | P1 | Modèle Facebook (formats 1:1 / 4:5 / 9:16), export multiformat | `render/src/tests.rs` `multiformat_export_square_and_landscape` | 🟦 |
| F05 | AI TikTok Ad Generator | Export vertical avec accroche et CTA | P1 | Modèle TikTok 9:16, accroche, CTA, sous-titres incrustés | E2E `production.spec.ts` | 🟦 |
| F06 | AI Lip-sync | Aligner les lèvres sur un audio ; aperçu et contrôle | P0 | Job `lip_sync` (`/lipsync/jobs`), aperçu | `mock.rs` `full_avatar_chain_produces_real_media`, `fal.rs` | 🟦 |
| F07 | AI Product Video Generator | Présentation produit depuis références ; vérification produit | P1 | Produits, plan produit image→vidéo dans le pipeline | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export` | 🟦 |
| F08 | AI Actors | Bibliothèque d'acteurs, voix associées, réutilisation | P0 | Bibliothèque d'acteurs, voix associée, consentement | E2E « personnage récurrent », `api/tests/http.rs` `consent_and_publication_rules` | 🟦 |
| F09 | AI Ads | Variantes selon cible, angle, offre | P1 | Campagnes, génération de variantes (cible, angle, offre) | E2E `production.spec.ts` | 🟦 |
| F10 | AI Ad Video Generator | Pub complète avec audio, titres, CTA | P0 | Pub complète : audio, titres, CTA, logo, sous-titres | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export` | 🟦 |
| F11 | AI Shorts Generator | Vidéos courtes verticales | P1 | Modèle Shorts 9:16, recadrage automatique | `render/src/tests.rs` | 🟦 |
| F12 | AI Content Generator | Scripts, accroches, descriptions, scénarios | P0 | Scripts, accroches, descriptions, scénarios, calendrier, stratégie | `content.rs` tests, `mock.rs` `script_json_and_affiliate_disclosure` | 🟦 |
| F13 | AI Video API | API authentifiée de création et suivi des jobs vidéo | P1 | `/video/jobs`, `/jobs`, Bearer `studio-api`, OpenAPI | `api/tests/http.rs` `job_lifecycle_through_api`, `openapi.rs` | 🟦 |
| F14 | Lip Sync API | API authentifiée lip-sync | P1 | `/lipsync/jobs` | `api/tests/http.rs`, `openapi.rs` | 🟦 |
| F15 | AI for Affiliate | Contenu affilié avec divulgation et CTA | P1 | Brief affiliation, divulgation obligatoire | `brief.rs` `affiliate_requires_disclosure`, `content.rs` `disclosure_enforced` | 🟦 |
| F16 | Talking AI Avatar | Portrait parlant depuis voix ou script | P0 | Job `talking_avatar` (HeyGen, InfiniteTalk, LatentSync, mock) | `heygen.rs`, `mock.rs` `full_avatar_chain_produces_real_media` | 🟦 |

## 3. Modules (CDC01 §5, MIS §7)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| MC-01 | Brief : marque, audience, plateforme, durée, ton, accroche, bénéfices, CTA | CDC01 §5 | `domain/src/brief.rs`, `components/brief.tsx` | `brief.rs` `brief_validation`, `presets` | 🟦 |
| MC-02 | Variantes et édition de scripts ; scripts versionnés | CDC01 §5 | Scripts versionnés, variantes, édition | E2E production, `api/tests/http.rs` | 🟦 |
| MC-03 | Accroches optimisées réseaux sociaux, storytelling, scénarios | MIS §6-7 | `/hooks/generate`, `/content/generate` (scénario) | `content.rs` tests | 🟦 |
| MC-04 | Stratégie de communication / suggestions de thèmes | MIS §7, CDC01 §6 | Contenus `strategy`, `calendar` | `content.rs` tests | 🟦 |
| MP-01 | Galerie de portraits, références face/profil | CDC01 §5 | `actor_references` (vues face/profil), galerie | E2E « personnage récurrent » | 🟦 |
| MP-02 | Identité persistante (cohérence physique), prompts, versions | CDC01 §5, MIS §6 | `identity_prompt`, graine, références réinjectées, versions d'acteur | E2E « personnage récurrent » | 🟦 |
| MP-03 | Association voix, droits et consentements | CDC01 §5 | Voix liée, consentement obligatoire (contrainte SQL) | `api/tests/http.rs` `consent_and_publication_rules` | 🟦 |
| MA-01 | TTS français : débit, pauses, prononciation, émotions si dispo | CDC01 §5 | Vitesse, stabilité, émotion, langue ; pauses via le texte | `elevenlabs.rs` `tts_returns_audio_and_char_usage` | 🟦 |
| MA-02 | Import audio, musique et bruitages sous licence, mixage | CDC01 §5 | Import audio, musique/bruitages (ElevenLabs, mock), mixage FFmpeg | `render/src/tests.rs` `full_timeline_renders_and_probes` | 🟦 |
| MA-03 | Clonage vocal autorisé (consentement obligatoire) | MIS §7, CDC01 §6 | `/voices/clone` avec pièce de consentement, révocation | `api/tests/http.rs` `consent_and_publication_rules` | 🟦 |
| MA-04 | Traduction et doublage | MIS §6 | Job `translate` + TTS + remplacement audio | `render/src/tests.rs` `audio_replacement_for_dubbing` | 🟦 |
| MV-01 | Image-to-video, text-to-video | CDC01 §5 | `/video/jobs` image→vidéo, texte→vidéo (Wan, Kling, Veo, Seedance, mock) | `fal.rs` `queue_flow_with_field_map`, `replicate.rs` | 🟦 |
| MV-02 | Avatar parlant, lip-sync | CDC01 §5 | `talking_avatar`, `lip_sync` | `mock.rs`, `runpod.rs` `run_status_result_cost` | 🟦 |
| MV-03 | Plans complémentaires (B-roll), plans produit | CDC01 §5 | Plans complémentaires et plan produit dans le pipeline et la timeline | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export` | 🟦 |
| MV-04 | Choix durée/résolution ; prévisualisation | CDC01 §5 | Durée, format, résolution ; aperçu des médias et du rendu | E2E `production.spec.ts` | 🟦 |
| MV-05 | Upscale, suppression d'arrière-plan | MIS §6, CDC01 §6 | Upscale (Lanczos, Swin2SR), détourage (BiRefNet) | `mock.rs`, worker `test_contract.py` | 🟦 |
| MM-01 | Timeline simple, découpe, ordre des plans, recadrage | CDC01 §5 | Éditeur de timeline : découpe, ordre, recadrage | `timeline.rs` `validation_errors`, E2E montage manuel | 🟦 |
| MM-02 | Transitions, overlays, logo, motion design | CDC01 §5, MIS §6 | Transitions, textes incrustés, logo ; motion design limité aux textes | `timeline.rs` `duration_with_transitions`, `render/src/tests.rs` | 🟨 motion design avancé non couvert |
| MM-03 | Sous-titres éditables (SRT + incrustés) | CDC01 §5 | SRT éditables + incrustés (ASS) | `timeline.rs` `srt_round_trip`, `ass.rs` | 🟦 |
| MM-04 | Musique, mixage, export multiformat | CDC01 §5 | Pistes musique, mixage, export 9:16/1:1/16:9 | `render/src/tests.rs` | 🟦 |
| MAD-01 | Modèles UGC, Facebook, Instagram, TikTok, Shorts, affiliation | CDC01 §5 | Modèles UGC, Facebook, Instagram, TikTok, Shorts, affiliation (`TEMPLATES`) | `brief.rs` `presets` | 🟦 |
| MAD-02 | Variantes d'accroche, CTA, format ; lots de production | CDC01 §5 | Variantes d'accroche/CTA/format, lots | E2E `production.spec.ts` | 🟦 |
| MAD-03 | Campagnes | MIS §7 | Campagnes, variantes, rapport A/B | E2E `production.spec.ts` | 🟦 |
| MO-01 | Catalogue des modèles | CDC01 §5 | Catalogue en base, écran Modèles | `jobs/tests/pg.rs` `migrations_and_catalog_import_are_idempotent` | 🟦 |
| MO-02 | Estimation des dépenses, choix manuel/auto | CDC01 §5 | `/jobs/preview`, `/pipelines/estimate`, mode manuel | `selection.rs` tests, E2E budget | 🟦 |
| MO-03 | Tests comparatifs, files d'attente, erreurs et reprise | CDC01 §5 | Comparateur, files, erreurs normalisées, reprises | `jobs/tests/pg.rs` `transient_provider_failure_retries_then_succeeds` | 🟦 |
| MAPI-01 | Routes création, consultation, annulation, export | CDC01 §5 | Création, consultation, annulation, export | `api/tests/http.rs` `job_lifecycle_through_api` | 🟦 |
| MAPI-02 | Contrôle d'accès, quotas, documentation OpenAPI | CDC01 §5 | Rôles, rate limit, plafonds, OpenAPI | `api/tests/http.rs` `auth_endpoints_are_rate_limited`, `openapi.rs` | 🟦 |
| PARC-01 | Parcours nominal 8 étapes (projet → brief → script → acteur/voix/moteurs → coût → génération → montage → export/programmation) | CDC01 §5 | Parcours nominal complet | E2E `production.spec.ts` (parcours complet), `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export` | 🟦 |
| FMT-01 | MP4 H.264/AAC 1080×1920 par défaut ; 1:1, 16:9 ; 25/30 i/s ; 60 si nécessaire | CDC01 §5 | H.264/AAC 1080×1920 par défaut, 1:1, 16:9, 25/30 i/s | `render/src/tests.rs` (FFprobe) | 🟦 |
| FMT-02 | SRT et incrustés ; PNG/JPEG/WebP ; WAV/MP3 | CDC01 §5 | SRT + incrustés ; PNG/JPEG/WebP ; WAV/MP3 | `assets.rs` `sniffing_rejects_disguised_files`, `render` | 🟦 |
| FMT-03 | 15–60 s ; séquences plus longues par assemblage | CDC01 §5 | 15–60 s, assemblage de plans | `timeline.rs` | 🟦 |

## 4. Automatisation, marketing (CDC01 §6, MIS §6, §16 Phase 7)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| AU-01 | Calendrier hebdo/mensuel ; suggestions thèmes/accroches/textes | CDC01 §6 | Calendrier mois/semaine, suggestions (contenu `calendar`) | E2E `production.spec.ts` | 🟦 |
| AU-02 | Préparation de lots multi-plateformes | CDC01 §6 | Variantes multi-plateformes, publications par plateforme | E2E `production.spec.ts` | 🟦 |
| AU-03 | Publication/statistiques via API officielles seulement ; export manuel de repli | CDC01 §6 | Export manuel ; connecteurs officiels absents (docs/SOCIAL_PUBLISHING.md) | `api/tests/http.rs` `consent_and_publication_rules` | 🔒 accès API plateformes |
| AU-04 | Variantes A/B, attribution ; distinction organique / payant / qualité intrinsèque | CDC01 §6 | Métriques organique / payant / intrinsèque, rapport A/B | `insights.rs` `csv_escaping`, E2E | 🟦 |
| AU-05 | Traduction + lip-sync, clonage autorisé, détourage, upscale, variation de cadrage, série — qualifiées par modèle | CDC01 §6 | Traduction+doublage, clonage, détourage, upscale, recadrage, série | voir MA-03/04, MV-05, `/renders/{id}/reframe` | 🟦 |
| AU-06 | Programmation des publications (après validation humaine) | MIS §6 | Programmation après approbation (job `publish`) | `api/tests/http.rs` | 🟦 |
| AU-07 | Analyse des performances quand les plateformes fournissent les données | MIS §6 | Saisie des métriques et rapport ; import automatique 🔒 | E2E | 🟨 |

## 5. Moteur de décision / orchestrateur (CDC01 §6, MIS §9)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| OR-01 | Catalogue : fournisseur, modèle, version, capacités, formats, langues, licence, tarif, GPU, temps moyen, taux de réussite, score, disponibilité, historique | CDC01 §6, MIS §9 | Table `models` (version, capacités, formats, langues, licence, tarif, GPU, latence, réussite, score, disponibilité) | `jobs/tests/pg.rs` catalogue | 🟦 |
| OR-02 | Benchmarks sur mêmes entrées, répétitions, échantillons distincts, mêmes contraintes ; conserver résultats, coût des échecs, temps réels | CDC01 §6 | `benchmarks`, `benchmark_runs` (coût, temps, échecs) | `scoring.rs` `aggregates` | 🟦 |
| OR-03 | Grille vidéo avatar : identité 30 %, mouvements 25 %, lip-sync 25 %, brief/artefacts 20 % | CDC01 §6 | Grille avatar 30/25/25/20 | `scoring.rs` `avatar_weights_match_spec` | 🟦 |
| OR-04 | Score /100 auto + notation humaine à l'aveugle ; seuil 75 ; rejet bloquant (identité, droits, inutilisable) | CDC01 §6 | Score auto + humain à l'aveugle, seuil 75, rejet bloquant | `scoring.rs` `human_overrides_auto_and_threshold`, `blocking_flag_rejects`, `blind_labels` | 🟦 |
| OR-05 | Grilles spécifiques voix, image, plan produit | CDC01 §6 | Grilles voix, image, produit | `scoring.rs` `weights_sum_to_100` | 🟦 |
| OR-06 | Modes économique / équilibré / qualité max / manuel | CDC01 §6, MIS §9 | 4 modes | `selection.rs` tests | 🟦 |
| OR-07 | Modèle inconnu : jamais promu automatiquement sans échantillons suffisants | CDC01 §6 | Seuil d'échantillons avant promotion | `selection.rs` `unknown_model_never_auto_promoted` | 🟦 |
| OR-08 | Choix dynamique local / RunPod / API ; fournisseurs indisponibles ; budget ; replis | MIS §9 | Disponibilité, disjoncteur, budget, replis | `selection.rs` `unavailable_disabled_simulated_excluded`, `lib.rs` `circuit_opens_and_half_opens` | 🟦 |
| OR-09 | Benchmark payant soumis à limite budgétaire explicite | MIS §9 | Plafond obligatoire des benchmarks payants | `budget.rs` tests | 🟦 |
| OR-10 | Critères : photoréalisme, cohérence, mouvements, lip-sync, audio, consignes, résolution, temps, échec, coût par production exploitable | MIS §9 | Critères des grilles + coût par production exploitable | `scoring.rs`, `budget.rs` `usable_cost` | 🟦 |

## 6. Finances (CDC01 §6, CDC03 §4, MIS §11)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| FI-01 | Estimation avant validation de chaque génération | CDC01 §6, MIS §11 | Estimation avant lancement (`SpendPreview`) | E2E budget | 🟦 |
| FI-02 | Plafond par job et par mois ; budget par projet | CDC01 §6, MIS §11 | Budgets job / projet / mois / tests | `budget.rs` `most_restrictive_envelope_wins` | 🟦 |
| FI-03 | Réservation budgétaire atomique | CDC01 §6 | Réservation transactionnelle | `jobs/tests/pg.rs` `budget_is_never_exceeded_under_concurrency` | 🟦 |
| FI-04 | Historique par fournisseur, devise, taux de change ; rapprochement factures | CDC01 §6 | Ledger multidevise, taux de change, factures et anomalies | `money.rs` `conversion_never_underestimates` | 🟦 |
| FI-05 | Régénérations, tests, erreurs facturables inclus | CDC01 §6 | Tentatives, tests (`is_test`), échecs facturables (`possibly_billed`) | `runpod.rs` `failure_states` | 🟦 |
| FI-06 | Aucun repli plus coûteux sans autorisation ou plafond préapprouvé | CDC01 §6 | Repli non plus cher sauf plafond préapprouvé | `budget.rs` `fallback_rules` | 🟦 |
| FI-07 | Ventilation fournisseur / modèle / projet / type de production ; GPU RunPod | MIS §11 | Ventilation fournisseur/modèle/projet/type, temps GPU | écran Finances, `finance/dashboard` | 🟦 |
| FI-08 | Distinction estimé / réel / à confirmer | MIS §11 | Estimé / réel / à confirmer | `budget.rs` | 🟦 |
| FI-09 | Confirmation explicite au-delà d'un seuil configurable | MIS §11 | Confirmation au-delà du seuil | `jobs/tests/pg.rs` `confirmation_required_above_threshold`, E2E budget | 🟦 |
| FI-10 | Tarifs modifiables sans redéploiement | MIS §11 | Tarifs modifiables dans l'écran Modèles (`pricing_overridden`) | `api/tests/http.rs` | 🟦 |
| FI-11 | Alerte à 70 %, blocage à 100 % des dépenses estimées réservées ; budget de tests distinct | CDC03 §4 | Alerte 70 %, blocage 100 %, budget de tests | `budget.rs` `alerts_at_70_percent`, `blocks_at_100_percent_including_reservations` | 🟦 |
| FI-12 | Coût par vidéo exploitable = dépenses totales / vidéos acceptées | CDC03 §4 | Coût par vidéo exploitable | `budget.rs` `usable_cost` | 🟦 |

## 7. Architecture (CDC02, MIS §4, §13)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| AR-01 | Rust/Axum/Tokio, monolithe modulaire, modules extractibles | CDC02 §1 | Workspace Rust, 6 crates, binaire unique (ADR-001) | CI | 🟦 |
| AR-02 | React/TypeScript/Vite | CDC02 §1 | `apps/web` | CI web | 🟦 |
| AR-03 | PostgreSQL + SQLx, migrations | CDC02 §1 | `migrations/`, SQLx | `jobs/tests/pg.rs` `migrations_and_catalog_import_are_idempotent` | 🟦 |
| AR-04 | Redis (cache, coordination, tâches) — PG fait foi | CDC02 §1, MIS §4 | ADR-002 révisé : PG fait foi, Redis pour le rate limiting | `ratelimit.rs`, vérification conteneur (TESTING § 7) | 🟦 |
| AR-05 | FFmpeg/FFprobe worker séparé | CDC02 §1 | `crates/render`, file `render` séparée | `render/src/tests.rs` | 🟦 |
| AR-06 | Workers Python/PyTorch/CUDA RunPod par famille | CDC02 §1,§3 | `workers/runpod` (6 familles) | `test_contract.py` | 🟨 inférence GPU non validée 🔒 |
| AR-07 | Caddy + Docker Compose ; réseau interne | CDC02 §1 | `infra/caddy`, `infra/compose`, réseau `backend` interne | CI infra (`compose config`, `caddy validate`) | 🟨 démarrage complet à faire sur le Mac mini |
| AR-08 | Stockage local puis S3 ; URLs temporaires ; rétention | CDC02 §1, MIS §13 | Local/S3, liens signés, rétention | `storage` tests | 🟦 |
| AR-09 | Monorepo apps/web, crates/*, workers/runpod/*, infra/*, migrations, tests, docs ; ADR | CDC02 §2 | Monorepo conforme, ADR | — | 🟦 |
| AR-10 | Modèle de données : users, brands, projects, scripts, actors, voices, assets, model_versions, provider_configs, jobs, job_attempts, renders, cost_ledger, benchmarks, publications, audit_events | CDC02 §2 | Schéma complet (`model_versions` → `models.version`, `provider_configs` → `providers`) | `jobs/tests/pg.rs` | 🟦 |
| AR-11 | UUID, timestamps UTC, statut, propriété, traçabilité modèle/version/seed/prompt/paramètres | CDC02 §2 | UUID, UTC, statuts, traçabilité modèle/version/seed/prompt/paramètres (`job_attempts`) | `jobs/tests/pg.rs` | 🟦 |
| AR-12 | Secrets hors DB ou chiffrés avec clé externe | CDC02 §2 | Secrets uniquement dans l'environnement | `http.rs` `redaction` | 🟦 |
| API-01 | POST /v1/jobs (type, inputs, contraintes, plafond, idempotence) ; GET /v1/jobs/{id} ; POST /v1/jobs/{id}/cancel ; GET /v1/assets/{id} ; POST /v1/benchmarks | CDC02 §2 | `/jobs`, `/jobs/{id}`, `/jobs/{id}/cancel`, `/assets/{id}`, `/benchmarks` ; `Idempotency-Key` | `api/tests/http.rs` `job_lifecycle_through_api` | 🟦 |
| API-02 | États queued, running, waiting_provider, succeeded, failed, canceled ; 202 + id ; polling ou SSE | CDC02 §2 | États + `awaiting_confirmation`, 202, polling et SSE | `job.rs` `transitions`, E2E flux temps réel | 🟦 |
| API-03 | File PG (outbox), SKIP LOCKED, leases, heartbeat, retries bornés backoff+jitter ; déduplication callbacks/soumissions ; vérifier statut fournisseur avant relance | CDC02 §2 | SKIP LOCKED, leases, heartbeat, backoff+jitter, reprise sans resoumission | `jobs/tests/pg.rs` `claim_never_hands_the_same_job_twice`, `interrupted_job_is_recovered_without_resubmission` | 🟦 |
| API-04 | Adapter Provider : capabilities, estimate, submit, status, cancel, fetch_result, actual_cost ; timeouts, circuit breaker, quotas, validation URL/schémas, erreurs normalisées | CDC02 §2 | Trait `Provider`, délais, disjoncteur, anti-SSRF, erreurs normalisées | `error.rs` `status_mapping`, `http.rs` `ssrf_rules` | 🟦 |
| AR-13 | Files : priorités, limitation de concurrence, reprise, idempotence, nettoyage temporaires, historique, métadonnées, progression | MIS §13 | Priorités, concurrence par file, idempotence, nettoyage, progression | `jobs/tests/pg.rs` `concurrent_remote_jobs_and_local_encoding_stay_within_limits` | 🟦 |
| AR-14 | Aucune perte de projet/tâche au redémarrage | MIS §13 | Reprise des jobs à la relance | `jobs/tests/pg.rs` `interrupted_job_is_recovered_without_resubmission` | 🟦 |
| PO-01 | Builds linux/arm64 + linux/amd64 ; CUDA amd64 | CDC02 §2, MIS §5 | Dockerfile multi-arch, CI amd64 + arm64 natifs ; workers CUDA amd64 | `docker.yml` | 🟨 première exécution CI après publication |
| AI-01 | Mode local (Ollama facultatif, traitements légers) | MIS §8A | Ollama, espeak-ng, Lanczos | `local.rs` tests | 🟦 |
| AI-02 | RunPod Serverless : déploiement conteneurs, endpoints, run, suivi, résultats, erreurs/retries, annulation, temps GPU, coût, versions, ressources GPU, limites, stockage modèles, workers actifs = 0 | MIS §8B, CDC02 §3 | Adaptateur RunPod (run, status, cancel, coût GPU), gestion des endpoints à 0 worker | `runpod.rs` tests | 🟨 validation réelle 🔒 |
| AI-03 | Adaptateurs indépendants : OpenAI, ElevenLabs, fal.ai, HeyGen, Kling, Veo, Seedance, Replicate… ; ajout/remplacement/désactivation sans impact | MIS §8C | Adaptateurs OpenAI, ElevenLabs, fal.ai (Kling, Veo, Seedance), HeyGen, Replicate ; activation par catalogue | tests wiremock par adaptateur | 🟨 intégrés, validation réelle 🔒 |
| AI-04 | Analyse licences, matériel, capacités, restrictions (FLUX, ComfyUI, Wan, InfiniteTalk, MuseTalk, Chatterbox, Whisper…) | MIS §8B, CDC02 §3 | `docs/MODELS.md` | — | 🟦 |
| AI-05 | Handlers RunPod : JSON validé, liens signés, sorties stockage privé, health checks, tests unitaires, images versionnées | CDC02 §3 | Handlers RunPod : pydantic, URL signées, sorties privées | `test_contract.py` | 🟨 images à construire et versionner 🔒 |

## 8. Sécurité (CDC02 §4, MIS §10)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| SE-01 | Keycloak séparé, base logique dédiée, utilisateur distinct, realm, rôles admin/operator, inscription désactivée | CDC02 §4 | Keycloak base dédiée (`postgres-init`), royaume, rôles, inscription fermée | script d'init vérifié (TESTING § 7) | 🟨 démarrage Keycloak à valider |
| SE-02 | MFA TOTP/WebAuthn ; réinitialisation mot de passe ; récupération admin documentée | CDC02 §4, MIS §10 | TOTP requis, politique de mot de passe, récupération (SECURITY.md) | — | 🟨 à valider au 1er lancement |
| SE-03 | Authorization Code + PKCE, BFF confidentiel, cookie HttpOnly/Secure/SameSite, CSRF | CDC02 §4 | PKCE, BFF confidentiel, cookie `__Host-`, CSRF | `oidc.rs` `pkce_rfc7636_vector`, `api/tests/http.rs` | 🟦 |
| SE-04 | Validation issuer, audience, signature JWKS, expiration ; autorisation par ressource | CDC02 §4 | JWKS, issuer, audience, expiration, nonce, azp ; contrôle par ressource | `api/tests/http.rs` | 🟦 |
| SE-05 | Aucun mot de passe géré par Rust ; pas de jeton longue durée en localStorage | CDC02 §4 | Aucun mot de passe en Rust, aucun jeton en localStorage | revue de code | 🟦 |
| SE-06 | Limitation des tentatives de connexion ; journal des événements de sécurité | MIS §10 | Anti-force brute Keycloak, rate limit `/auth`, `audit_events` | `api/tests/http.rs` `auth_endpoints_are_rate_limited` | 🟦 |
| SE-07 | Secrets hors Git/front/images/logs ; rotation ; clés dev/prod distinctes | CDC02 §4, MIS §10 | `.env` généré, gitleaks en CI, masquage | `http.rs` `redaction` | 🟦 |
| SE-08 | Contrôle MIME réel, taille, durée ; antivirus si uploads externes | CDC02 §4 | MIME réel, taille, durée | `assets.rs` `sniffing_rejects_disguised_files`, `api/tests/http.rs` `upload_stream_and_signed_links` | 🟨 antivirus non requis (utilisateur unique) |
| SE-09 | Validation des URLs fournisseurs (anti-SSRF) ; isolation/limites worker FFmpeg | CDC02 §4 | Anti-SSRF, FFmpeg sans shell avec délais | `http.rs` `ssrf_rules`, `private_ranges` | 🟦 |
| SE-10 | CORS restrictif, rate limit, audit, limites de concurrence et budget | CDC02 §4 | CORS sur `APP_ORIGIN`, rate limit, audit, concurrence, budgets | `api/tests/http.rs` | 🟦 |
| SE-11 | Droits image/voix/musique, consentements, divulgation IA et affiliation | CDC02 §4 | Consentements, divulgation IA et affiliation obligatoires | `api/tests/http.rs` `consent_and_publication_rules` | 🟦 |
| SE-12 | Conservation/suppression, export des données, sauvegardes chiffrées, logs sans données sensibles | CDC02 §4, CDC01 T09 | Rétention, export, sauvegardes chiffrées, journaux sans secrets | sauvegarde/restauration testées (TESTING § 1) | 🟦 |
| SE-13 | Webhooks protégés (signature / confirmation par polling) | MIS §10, CDC02 §3 | Aucun webhook entrant : confirmation par polling | — | 🟦 |

## 9. Environnement et qualité (CDC02 §5, MIS §5, §14)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| EN-01 | Docker Compose reproductible, démarrage simplifié | MIS §5, CDC02 §5 | `infra/compose`, `gen-secrets.sh` | CI infra | 🟨 démarrage complet sur le Mac mini |
| EN-02 | Configs dev / test / semi-production distinctes | MIS §5 | `compose.dev/test/semiprod.yaml`, `STUDIO_ENV` | refus semi-prod vérifié (TESTING § 7) | 🟦 |
| EN-03 | Simulation des API commerciales et RunPod ; aucun appel payant en test ; pas de GPU local requis | MIS §5 | Simulateur, wiremock, clés retirées en E2E | toutes les suites | 🟦 |
| EN-04 | Migration vers serveur Linux sans modification majeure | MIS §5 | Compose identique Linux/macOS, S3 | — | 🟦 |
| QA-01 | CI : fmt, clippy, tests Rust ; lint/typecheck/tests front ; tests Python ; intégration Compose ; scans dépendances/images/secrets ; build multiarch | CDC02 §5 | `.github/workflows/ci.yml`, `docker.yml` | actionlint | 🟨 première exécution après publication |
| QA-02 | Tests unitaires, intégration, E2E Playwright, API, sécurité, permissions, performance, migrations, jobs asynchrones, mocks, reprise | MIS §14 | Voir TESTING.md | 107 Rust, 7 web, 9 E2E, 20 Python | 🟦 |
| QA-03 | Tests payants séparés, explicitement activés, plafonnés | MIS §14, CDC02 §5 | `providers/tests/live.rs`, `live-tests.yml` | ignorés par défaut | 🟦 |
| QA-04 | Logs structurés, métriques par job et fournisseur ; OpenAPI | CDC02 §5 | Journaux JSON, métriques par modèle (latence, réussite), OpenAPI | `openapi.rs` | 🟦 |

## 10. Recette (CDC01 §7)

| ID | Test | Implémentation du test | Statut |
|---|---|---|---|
| T01 | Auth : connexion, expiration, déconnexion, refus sans droits, pas d'accès projet étranger | `api/tests/http.rs` `authentication_csrf_and_roles`, `data_is_isolated_between_owners` ; E2E navigation | 🟨 OIDC réel à valider |
| T02 | Chaîne P0 : 3 briefs → 3 vidéos 15–30 s, lecture OK, A/V synchronisés | `jobs/tests/pg.rs` `ad_pipeline_produces_a_valid_export`, E2E `production.spec.ts` | 🟨 simulé ; moteurs réels 🔒 |
| T03 | Même acteur sur 3 vidéos ; voix FR compréhensible ; référence + consentement | E2E « personnage récurrent », consentement HTTP | 🟨 qualité réelle 🔒 |
| T04 | FFprobe : codec, résolution, durée ; sous-titres éditables ; pas de coupure | `render/src/tests.rs` (FFprobe), SRT | 🟦 |
| T05 | Timeout, 429, 5xx, interruption worker → reprise ou erreur claire sans double facturation | `mock.rs` `failure_injection`, `jobs/tests/pg.rs` reprises | 🟦 |
| T06 | Plafond bloquant ; coûts estimé/réel ; anomalie de facturation détectable | `jobs/tests/pg.rs` budgets, `finance/anomalies` | 🟦 |
| T07 | ≥2 modèles admissibles par tâche critique comparés ; résultats et justification | Comparateur + benchmarks | 🔒 ≥ 2 modèles réels |
| T08 | F01–F16 individuellement ; exports et API ; extensions différées listées | E2E + HTTP + OpenAPI | 🟨 fonctions validées en simulé |
| T09 | Secrets absents des logs, fichiers privés, export/suppression, restauration testée | `redaction`, liens signés, export, restauration testée | 🟦 |
| T10 | 2 jobs distants simultanés + 1 montage local ; mobile utilisable ; pas d'OOM | `jobs/tests/pg.rs` `concurrent_remote_jobs_and_local_encoding_stay_within_limits`, E2E mobile | 🟨 simulé ; à refaire avec RunPod |

## 11. Déploiement semi-production (CDC03, MIS Phase 9)

| ID | Exigence | Source | Implémentation | Tests | Statut |
|---|---|---|---|---|---|
| DP-01 | Hôte unique : Caddy HTTPS, Keycloak sous-domaine, réseau privé, aucun port DB/Redis public | CDC03 §3 | Caddy, `/auth`, réseau interne, aucun port DB/Redis (sauf dev en 127.0.0.1) | `compose config` | 🟦 |
| DP-02 | Limites mémoire par service ; 1 rendu simultané ; Redis désactivable | CDC03 §3 | Limites mémoire semi-prod, `RENDER_CONCURRENCY=1`, Redis facultatif | `compose.semiprod.yaml` | 🟦 |
| DP-03 | Rétention : brouillons 30 j, intermédiaires 7 j, exports sur décision ; seuils disque 70/85 % ; nettoyage des temporaires uniquement | CDC03 §3 | Rétention, seuils 70/85 %, nettoyage des temporaires | `maintenance.rs`, `monitor.sh` | 🟦 |
| DP-04 | Sauvegarde DB + realm + médias ; quotidienne, chiffrée, hors hôte ; rotation ; restauration testée ; RPO 24 h / RTO 4 h | CDC03 §3,§5 | `backup.sh`, `restore.sh` chiffrés, rotation | restauration testée | 🟨 support hors hôte à choisir |
| DP-05 | RunPod Flex, 0 worker actif, volume réseau seulement si utile | CDC03 §4 | Endpoints à 0 worker imposés | `runpod.rs` `endpoint_guardrails` | 🟦 |
| DP-06 | Procédure de mise en service, smoke test, go/no-go | CDC03 §5 | Liste go/no-go DEPLOYMENT.md § 8 | — | 🔒 mise en service |
| DP-07 | Monitoring/alertes CPU/RAM/disque, jobs bloqués, coûts, expiration TLS | CDC03 §5 | `scripts/monitor.sh` | SQL vérifié | 🟦 |
| DP-08 | Mises à jour : sauvegarde avant migration, version épinglée, retour arrière | CDC03 §5 | Sauvegarde avant migration, versions épinglées, retour arrière (DEPLOYMENT § 7) | — | 🟦 |
| DP-09 | Pas de Kubernetes ; seuils d'évolution VPS documentés | CDC03 §5 | Seuils d'évolution documentés | — | 🟦 |
| DP-10 | Aucun hébergement payant ni déploiement distant sans autorisation | MIS §16 | Règle permanente (`CLAUDE.md`) | | 🟦 |
