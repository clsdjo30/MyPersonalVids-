# Journal des modifications

Format : [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/), versions sémantiques.

## [Non publié]

### Ajouté
- Socle Rust : domaine (budget, sélection, scores, timeline, brief), stockage local/S3 avec
  liens signés, schéma PostgreSQL, catalogue initial (9 fournisseurs, 33 modèles).
- Fournisseurs : simulateur produisant de vrais médias avec injection de pannes, espeak-ng,
  Ollama, RunPod Serverless, OpenAI, ElevenLabs, fal.ai, HeyGen, Replicate ; client HTTP
  anti-SSRF, disjoncteur.
- File de jobs durable PostgreSQL (SKIP LOCKED, leases, heartbeat, reprises, NOTIFY),
  orchestrateur 4 modes, replis plafonnés, budgets et réservations, maintenance et rétention.
- Rendu FFmpeg : timeline, découpe, recadrage, transitions, logo, sous-titres SRT/ASS,
  musique, exports 9:16 / 1:1 / 16:9 ; pipeline publicitaire complet.
- API Axum : BFF Keycloak (PKCE), jetons Bearer, CSRF, rate limiting, audit, export des
  données, OpenAPI 3.1, flux SSE.
- Interface React en français : 15 écrans, responsive, temps réel, tests E2E bureau et mobile.
- Infrastructure : image Docker multi-arch, Compose dev/test/semi-prod, Caddy, royaume
  Keycloak (MFA, inscription fermée), génération de secrets, création d'utilisateurs.
- Workers RunPod Python (image, détourage, voix, vidéo, lip-sync, transcription).
- CI GitHub Actions, construction multi-arch native, tests payants manuels plafonnés.
- Sauvegarde chiffrée, restauration vérifiée, script de surveillance.
- Documentation complète et matrice de traçabilité.
