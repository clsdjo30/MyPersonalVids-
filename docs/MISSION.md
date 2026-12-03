# Mission (résumé)

Résumé du message initial du projet, auquel renvoie REQUIREMENTS_TRACEABILITY.md (« MIS »).

- **§1–3 Rôle et cible** : architecte et développeur principal d'un studio de production
  audiovisuelle et publicitaire IA comparable à Arcads ; usage personnel d'abord, évolutif
  vers le multi-utilisateur et un usage commercial ; ordinateur, tablette, mobile.
- **§4 Pile** : Rust/Axum/Tokio, React + TypeScript, PostgreSQL + SQLx, Redis, Keycloak,
  services IA Python, FFmpeg, RunPod Serverless, Caddy, Docker Compose, GitHub Actions.
- **§5 Environnement** : développement sur Mac mini, aucun hébergement payant, Compose
  reproductible ARM64 + AMD64, configurations dev / test / semi-production, API commerciales
  et RunPod simulées, aucun appel payant en test, aucun GPU local requis.
- **§6 Fonctions** : F01–F16 (UGC, avatars, TTS, publicités Facebook/TikTok, lip-sync, vidéo
  produit, acteurs, variantes, shorts, contenus, API vidéo et lip-sync, affiliation, avatar
  parlant) plus traduction, clonage autorisé, détourage, upscale, calendrier, publication
  programmée après validation, analyse des performances.
- **§7 Modules** : création, personnages, audio, vidéo, montage, publicité, orchestrateur, API.
- **§8 Modes IA** : local (Ollama facultatif), RunPod (workers à 0 actif), adaptateurs
  commerciaux (OpenAI, ElevenLabs, fal.ai, HeyGen, Kling, Veo, Seedance, Replicate…) avec
  statuts simulé / intégré / validé.
- **§9 Orchestrateur** : catalogue, benchmarks, modes économique / équilibré / qualité /
  manuel, replis, budgets ; benchmark payant plafonné.
- **§10 Sécurité** : Keycloak OIDC + PKCE, MFA, rôles, inscription désactivée, anti-force
  brute, journal de sécurité, secrets hors Git, webhooks protégés.
- **§11 Finances** : estimation, plafonds, confirmation au-delà d'un seuil, estimé / réel /
  à confirmer, ventilation, tarifs modifiables.
- **§12 Interface** : professionnelle, en français, i18n, 15 écrans, aucune fonction fictive.
- **§13 Données et files** : priorités, concurrence, reprise, idempotence, aucune perte au
  redémarrage, stockage local puis S3.
- **§14 Tests** : unitaires, intégration, E2E Playwright, API, sécurité, permissions,
  performance, migrations, jobs asynchrones, mocks, reprise ; tests payants séparés,
  explicites, plafonnés.
- **§15 Documentation** obligatoire (README, CLAUDE, ARCHITECTURE, ROADMAP, TASKS, PROGRESS,
  CHANGELOG, SECURITY, TESTING, DEPLOYMENT, DECISIONS, REQUIREMENTS_TRACEABILITY, .env.example).
- **§16 Règles** : aucun secret commité ; aucun achat, appel payant, déploiement distant ou
  publication réelle sans autorisation ; pas de poussée GitHub automatique ; ne rien
  détruire d'étranger au projet ; intervention de l'utilisateur seulement pour une décision
  bloquante, une dépense, un accès externe ou une opération irréversible.
