# Tâches

## Terminé

- [x] Domaine : budget, sélection, scores, timeline, brief, argent, transitions
- [x] Stockage local/S3, liens signés ; schéma PostgreSQL complet
- [x] Adaptateurs : mock (médias réels), espeak-ng, Ollama, RunPod, OpenAI, ElevenLabs, fal.ai (Kling, Veo, Seedance, InfiniteTalk, sync), HeyGen, Replicate
- [x] File durable, orchestrateur, replis plafonnés, reprise sans resoumission, maintenance
- [x] Rendu FFmpeg (timeline, sous-titres, logo, transitions, multiformat), pipeline publicitaire
- [x] API Axum (144 opérations), BFF Keycloak, Bearer, CSRF, rate limit, audit, OpenAPI, SSE
- [x] Interface : 15 écrans, i18n, responsive, temps réel ; E2E bureau et mobile
- [x] Image Docker, Compose dev/test/semi-prod, Caddy, royaume Keycloak, scripts de secrets et d'utilisateurs
- [x] Workers RunPod Python (6 familles), tests du contrat
- [x] CI GitHub Actions, build multi-arch natif, tests payants manuels plafonnés
- [x] Sauvegarde chiffrée, restauration testée, surveillance
- [x] Documentation obligatoire et traçabilité

## À faire avec l'utilisateur (accès, dépense ou décision)

- [ ] Autoriser la publication du dépôt sur GitHub (dépôt public : vérifier le contenu de `docs/specs/`)
- [ ] Premier lancement sur le Mac mini : construction de l'image, Keycloak, compte administrateur + TOTP
- [ ] Valider le parcours OIDC réel et l'étape d'exécution de l'image (non vérifiables dans l'environnement de développement)
- [ ] Recette T01–T10 (TESTING.md § 8)
- [ ] Décider des moteurs à activer et des budgets ; valider un modèle RunPod puis un fournisseur commercial
- [ ] Choisir le support de sauvegarde hors hôte
- [ ] Accès distant (VPN) ; connecteurs sociaux si souhaités

## Dette technique connue

- `serde_yaml` (dépendance `unsafe-libyaml` non maintenue) pour le catalogue : migrer vers un autre analyseur YAML.
- Les bases de test PostgreSQL d'un test interrompu ne sont pas supprimées (nettoyage manuel `studio_test_*`).
- LatentSync : épingler `LATENTSYNC_REF` sur une version publiée avant la première construction.
