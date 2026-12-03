# Feuille de route

| Phase | Contenu | État |
|---|---|---|
| 0. Cadrage | Lecture des 3 CDC et de la mission, ADR, matrice de traçabilité | ✅ |
| 1. Socle | Domaine, stockage, migrations, configuration dev/test/semi-prod | ✅ |
| 2. Moteurs | Contrat fournisseur, simulateur réaliste, local, RunPod, adaptateurs commerciaux | ✅ intégrés, ⏳ validation réelle |
| 3. Jobs | File durable PostgreSQL, orchestrateur, budget, replis, reprise, maintenance | ✅ |
| 4. Production | Rendu FFmpeg, pipeline publicitaire, sous-titres, multiformat | ✅ |
| 5. API et auth | Axum, BFF Keycloak, Bearer, OpenAPI, SSE | ✅ (OIDC réel à valider au 1er lancement) |
| 6. Interface | 15 écrans en français, responsive, temps réel | ✅ |
| 7. Marketing | Campagnes, A/B, calendrier, publications validées, export manuel | ✅ (connecteurs sociaux 🔒 accès externes) |
| 8. Infrastructure | Image multi-arch, Compose, Caddy, Keycloak, CI, sauvegardes, surveillance | ✅ |
| 9. Mise en service locale | Premier lancement sur le Mac mini, recette T01–T10 avec l'utilisateur | ⏳ utilisateur |
| 10. Validation des moteurs | RunPod puis API commerciales, un modèle à la fois, budget plafonné | 🔒 autorisation de dépense |
| 11. Semi-production | Hôte permanent (Mac mini ou VPS), accès distant VPN | 🔒 décision utilisateur |

## Évolutions envisagées

- Connecteurs officiels TikTok, YouTube, Meta, LinkedIn (publication et statistiques).
- Remplacement de F5-TTS (non commercial) par un TTS ouvert à licence commerciale (Chatterbox).
- Multi-utilisateur : organisations, partage de projets, quotas par utilisateur (ADR-010).
- Antivirus des téléversements si des utilisateurs externes sont ouverts (SE-08).
- Import automatique des factures fournisseurs pour le rapprochement.
