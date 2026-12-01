# Avancement

_Dernière mise à jour : 2026-12-01._

## Synthèse

L'application est **exploitable de bout en bout en local avec les moteurs simulés et locaux** :
projet → brief → script → personnage et voix → estimation → génération → montage → rendu →
validation → export / programmation, avec budgets, historique des coûts, temps réel et
comparateur. Les moteurs RunPod et commerciaux sont **intégrés mais non validés** (aucune
dépense autorisée). La pile Compose (Keycloak, Caddy, PostgreSQL, Redis) est écrite et
validée statiquement ; son premier démarrage complet se fera sur le Mac mini.

## Preuves

| Domaine | Preuve | Résultat |
|---|---|---|
| Rust | `cargo test --workspace` avec PostgreSQL | 107 réussis, 3 ignorés (payants) |
| Qualité Rust | `cargo fmt --check`, `cargo clippy -D warnings` | propre |
| Interface | `tsc`, vitest, `vite build` | propre, 7 réussis |
| E2E | Playwright bureau + Pixel 7 contre l'API réelle | 9 réussis |
| Workers | pytest | 20 réussis |
| Image | étapes interface et Rust construites ; binaire lancé sur Debian bookworm | migrate, seed, serve, readyz OK |
| Compose / Caddy / scripts | `compose config` ×3, `caddy validate` ×2, shellcheck, actionlint | propre |
| Sauvegarde | sauvegarde → corruption → restauration | restauration identique, mauvaise phrase refusée |
| Audit dépendances | `cargo audit`, `npm audit` | 0 vulnérabilité (3 crates non maintenues signalées) |

## Couverture des exigences

Voir REQUIREMENTS_TRACEABILITY.md. Résumé : F01–F16 implémentés (moteurs simulés et
locaux) ; exigences d'architecture, sécurité, finances et tests implémentées ; les éléments
🔒 attendent un accès, une dépense ou une décision de l'utilisateur.

## Limites connues

- Keycloak et le parcours OIDC complet n'ont pas pu être démarrés ici (image inaccessible) ;
  l'étape finale de l'image (paquets Debian) est construite par la CI.
- Qualité réelle des vidéos, voix et lip-sync non évaluée : dépend des moteurs validés.
- Publication sociale : export manuel uniquement (aucun connecteur officiel configuré).
- F5-TTS (voix RunPod) est non commercial ; exclu automatiquement si l'usage commercial est activé.
