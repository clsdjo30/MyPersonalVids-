# Consignes pour les agents de développement

Studio de production audiovisuelle IA (voir README.md, ARCHITECTURE.md). Interface et
documentation **en français**. Code, identifiants et messages de commit : français pour les
textes, anglais pour les identifiants.

## Règles permanentes (mission, non négociables)

- Aucun secret, mot de passe ou jeton dans Git. Les secrets viennent de `.env` (généré par
  `scripts/gen-secrets.sh`, ignoré). Le royaume Keycloak ne contient que des `${VARIABLE}`.
- Aucun achat, appel d'API payant, déploiement distant, hébergement payant ou publication
  réelle sans autorisation explicite de l'utilisateur. Les tests payants restent `#[ignore]`
  et derrière `STUDIO_LIVE_TESTS=i-accept-costs`.
- Ne pas pousser vers GitHub sans autorisation.
- Ne pas détruire de fichiers existants ni de modifications sans rapport avec la tâche.
- Inscription publique désactivée ; MFA ; consentement obligatoire pour voix et visages réels.
- Pas de bouton ni d'écran sans comportement réel : toute action de l'interface appelle
  l'API et a un effet vérifiable.
- Ne jamais déclarer une fonction terminée sans preuve (test, capture, sortie de commande).
  Distinguer **simulé**, **intégré** et **validé** pour chaque moteur.
- Mettre à jour PROGRESS.md, TASKS.md, CHANGELOG.md et REQUIREMENTS_TRACEABILITY.md à chaque
  étape livrée ; consigner toute décision structurante dans DECISIONS.md (ADR).

## Commandes

```bash
export STUDIO_TEST_DATABASE_URL=postgres://studio:studio-dev@localhost:5432/postgres
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
python3 scripts/gen_openapi.py              # après tout ajout ou changement de route
cd apps/web && npm run typecheck && npm test && npm run build && npx playwright test
cd workers/runpod && python3 -m pytest -q
```

## Conventions

- Règles métier pures dans `crates/domain` (testées sans base) ; accès base et effets dans
  `crates/jobs` ; HTTP dans `crates/api`. Requêtes SQLx vérifiées à l'exécution (ADR-004) ;
  chaque requête filtre par `owner_id`.
- Montants en micro-unités entières avec devise explicite (ADR-005).
- Nouveau fournisseur : implémenter `Provider` dans `crates/providers/src/adapters`, tests
  wiremock reproduisant l'API officielle, entrée dans `config/catalog.yaml`, maturité
  `integrated` jusqu'à un appel réel autorisé.
- Nouvelle route : l'ajouter à `scripts/gen_openapi.py` (le test `every_route_is_documented`
  échoue sinon) et au client de l'interface.
- Textes de l'interface uniquement via i18next (`apps/web/src/i18n/fr.ts`) ; le test des
  clés échoue si une clé manque.
- Format Rust : `rustfmt.toml` (largeur 180).
