# Déploiement et exploitation

Cible initiale : **Mac mini** (Apple Silicon, Docker Desktop ou OrbStack), usage personnel,
accès depuis le réseau local puis, plus tard, à distance par VPN ou tunnel. La même pile
Compose fonctionne sans modification sur un serveur Linux amd64 ou arm64 (OCI, OVH VPS).

> Aucune de ces procédures ne déclenche de dépense : les fournisseurs payants restent
> désactivés tant qu'aucune clé n'est renseignée, et la publication sur les réseaux reste
> manuelle (export). Toute mise en service distante, tout hébergement payant et toute clé de
> fournisseur relèvent d'une décision explicite de l'utilisateur.

## 1. Pile et environnements

| Service | Image | Rôle | Exposé |
|---|---|---|---|
| caddy | caddy:2.10-alpine | HTTPS, en-têtes de sécurité, compression, proxy | 80, 443 |
| api | studio (local) | API, interface statique, SSE | non (via Caddy) |
| worker | studio (local) | files `ai`, `render`, `system`, maintenance | non |
| migrate | studio (local) | migrations + import du catalogue, puis arrêt | non |
| keycloak | quay.io/keycloak/keycloak:26.4 | identité, MFA, sous `/auth` | non (via Caddy) |
| postgres | postgres:17-alpine | bases `studio` et `keycloak` (rôles distincts) | non |
| redis | redis:7.4-alpine | rate limiting partagé (facultatif) | non |

| Fichier | Usage |
|---|---|
| `infra/compose/compose.yaml` | pile commune |
| `infra/compose/compose.dev.yaml` | Keycloak `start-dev`, PostgreSQL/Redis exposés sur 127.0.0.1 |
| `infra/compose/compose.semiprod.yaml` | `STUDIO_ENV=semi-prod` (démarrage refusé si OIDC, secret de signature ou cookies sécurisés manquent ; moteurs simulés interdits), limites mémoire, rotation des journaux |
| `infra/compose/compose.test.yaml` | pile jetable autonome (base en mémoire, moteurs simulés, connexion de développement) |

Raccourci conseillé (à mettre dans `~/.zshrc`) :

```bash
alias studio='docker compose --env-file .env -f infra/compose/compose.yaml -f infra/compose/compose.dev.yaml'
# semi-production : remplacer compose.dev.yaml par compose.semiprod.yaml
```

## 2. Première installation

```bash
scripts/gen-secrets.sh            # .env avec mots de passe et secrets aléatoires (refuse d'écraser)
$EDITOR .env                      # STUDIO_DOMAIN, CADDY_TLS, HTTP_BIND, options
studio up -d --build              # construit l'image (10–20 min la première fois) et démarre
studio ps                         # tous les services « healthy », migrate « exited (0) »
scripts/keycloak-user.sh vous@exemple.fr admin
```

Connexion : `https://<STUDIO_DOMAIN>`. Au premier accès Keycloak impose le changement du
mot de passe temporaire et l'enrôlement d'une application TOTP (Aegis, 2FAS, Google
Authenticator…). L'inscription publique est désactivée : seuls les comptes créés par
`keycloak-user.sh` (ou la console) existent.

**Console Keycloak** : `https://<STUDIO_DOMAIN>/auth/admin/` (réseau local uniquement), compte
`KC_BOOTSTRAP_ADMIN_USERNAME` / `KC_BOOTSTRAP_ADMIN_PASSWORD` de `.env`. Ce compte est
**temporaire** : créer un administrateur permanent du royaume `master` avec MFA, puis
supprimer le compte d'amorçage.

### Certificat local

Avec `CADDY_TLS=internal`, Caddy signe le certificat avec sa propre autorité. Pour éviter
l'avertissement du navigateur sur le Mac mini :

```bash
docker compose ... cp caddy:/data/caddy/pki/authorities/local/root.crt ./caddy-root.crt
sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain caddy-root.crt
```

Sur iPhone/iPad : s'envoyer `caddy-root.crt`, l'installer (Réglages → Profil téléchargé),
puis l'activer dans Réglages → Général → Informations → Réglages des certificats. Sur
Android : Paramètres → Sécurité → Installer un certificat CA.

### Accès depuis d'autres appareils

`studio.localhost` ne fonctionne que sur le Mac mini. Pour les autres appareils du réseau :

1. Donner au Mac mini une adresse fixe (réservation DHCP sur la box).
2. Choisir un nom, par exemple `studio.lan`, et le faire résoudre vers cette adresse (DNS
   local de la box, Pi-hole, ou entrée `/etc/hosts` sur chaque appareil qui le permet).
3. `STUDIO_DOMAIN=studio.lan` dans `.env`, puis `studio up -d` (Keycloak met à jour les URL
   de redirection à l'import uniquement : voir § 6 « Changer de nom d'hôte »).

Accès hors du domicile : VPN (WireGuard, Tailscale) recommandé plutôt qu'une ouverture de
ports. Un nom de domaine public avec `CADDY_TLS=auto` est possible mais expose le service à
Internet : décision à prendre explicitement.

## 3. Configuration

Toutes les variables sont décrites dans [`.env.example`](.env.example). Points principaux :

| Variable | Effet |
|---|---|
| `STUDIO_ENV` | `dev`, `test` ou `semi-prod` (strict) |
| `ALLOW_SIMULATED` | autorise les moteurs simulés (forcé à `false` en semi-production) |
| `PUBLIC_BASE_URL` | URL joignable par les fournisseurs distants pour lire/écrire les médias quand le stockage est local (sinon utiliser S3) |
| `STORAGE_BACKEND=s3` | stockage objet (MinIO, R2, S3) : URL pré-signées pour RunPod et les API |
| `OLLAMA_BASE_URL` | texte local gratuit : `brew install ollama && ollama pull llama3.2` sur le Mac mini |
| `*_API_KEY` | active l'adaptateur correspondant ; les budgets et confirmations s'appliquent |
| `AI_CONCURRENCY`, `RENDER_CONCURRENCY` | parallélisme des files ; 1 rendu simultané conseillé (CDC03) |

Les tarifs, modèles et budgets se modifient dans l'interface (Modèles, Finances) sans
redéploiement ; `config/catalog.yaml` n'initialise que les entrées absentes.

## 4. RunPod Serverless (moteurs ouverts sur GPU)

**Décision et dépense de l'utilisateur** : créer un compte, une clé API et des endpoints
engage des frais à l'usage. Procédure recommandée, un modèle à la fois :

1. Construire et pousser l'image du worker vers **votre** registre (amd64) :
   `docker buildx build --platform linux/amd64 --build-arg FAMILY=transcribe -t <registre>/studio-worker-transcribe:0.1.0 --push workers/runpod`
2. Dans l'interface, **Paramètres → RunPod** : créer l'endpoint (gabarit, GPU, `idleTimeout`
   court, délai d'exécution maximal). L'interface crée toujours l'endpoint avec
   `workersMin=0` (aucun worker facturé au repos) et demande une confirmation explicite.
3. Renseigner l'identifiant d'endpoint dans le modèle correspondant (**Modèles** → `remote_id`),
   activer le fournisseur RunPod et définir un budget mensuel et un plafond par job.
4. Lancer un job de test court, vérifier le coût réel (temps GPU) dans **Finances**, puis
   marquer le modèle comme validé.

Les poids sont téléchargés au premier démarrage dans le volume réseau RunPod
(`HF_HOME=/runpod-volume/hf`) ; sans volume réseau, chaque démarrage à froid les retélécharge.

## 5. Sauvegardes et restauration (RPO 24 h, RTO 4 h)

```bash
mkdir -p ~/.config/studio && openssl rand -base64 48 > ~/.config/studio/backup.pass && chmod 600 ~/.config/studio/backup.pass
# Conserver une copie de backup.pass hors du Mac mini (gestionnaire de mots de passe) : sans elle, les archives sont illisibles.
BACKUP_DIR=/Volumes/Sauvegardes/studio scripts/backup.sh
```

L'archive contient les bases `studio` et `keycloak` (royaume, utilisateurs, MFA) et les
médias, avec empreintes SHA-256 ; rotation `BACKUP_KEEP_DAYS` (14 jours par défaut).

Planification quotidienne sur macOS : `~/Library/LaunchAgents/fr.studio.backup.plist`

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>fr.studio.backup</string>
  <key>ProgramArguments</key><array><string>/chemin/vers/studio/scripts/backup.sh</string></array>
  <key>EnvironmentVariables</key><dict><key>BACKUP_DIR</key><string>/Volumes/Sauvegardes/studio</string>
    <key>PATH</key><string>/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin</string></dict>
  <key>StartCalendarInterval</key><dict><key>Hour</key><integer>3</integer><key>Minute</key><integer>0</integer></dict>
  <key>StandardOutPath</key><string>/tmp/studio-backup.log</string>
  <key>StandardErrorPath</key><string>/tmp/studio-backup.log</string>
</dict></plist>
```

`launchctl load ~/Library/LaunchAgents/fr.studio.backup.plist`. Sur Linux :
`0 3 * * * BACKUP_DIR=/srv/backup/studio /opt/studio/scripts/backup.sh`.

**Hors hôte** : synchroniser `BACKUP_DIR` vers un second support (disque tournant, NAS,
stockage objet via `rclone sync`). Les archives sont chiffrées avant de quitter l'hôte.

**Restauration** (destructive, confirmation écrite demandée) :

```bash
scripts/restore.sh /Volumes/Sauvegardes/studio/studio-20270101T030000Z.tar.enc
```

Tester une restauration au moins une fois par trimestre sur une pile jetable
(`COMPOSE_PROJECT_NAME=studio-restauration`), comme décrit dans TESTING.md.

## 6. Exploitation courante

| Tâche | Commande |
|---|---|
| État | `studio ps`, `curl -k https://<domaine>/api/v1/readyz` |
| Journaux | `studio logs -f api worker` (JSON en semi-production) |
| Surveillance | `scripts/monitor.sh` toutes les 15 min (launchd/cron), `MONITOR_NOTIFY=macos` pour une notification |
| Nettoyage | automatique (worker, chaque minute) : temporaires et médias expirés uniquement ; manuel : **Administration → Maintenance** |
| Utilisateur | `scripts/keycloak-user.sh <email> [admin\|operator\|viewer]` |
| Export des données | **Paramètres → Compte → Exporter** (JSON) |

**Seuils disque** : alerte à 70 %, critique à 85 % (journal du worker, `monitor.sh`, page
Administration).

**Changer de nom d'hôte** : l'import du royaume n'a lieu qu'à la création. Après un
changement de `STUDIO_DOMAIN`, mettre à jour dans la console Keycloak (client `studio-web`)
les « Valid redirect URIs », « Valid post logout redirect URIs » et « Web origins ».

## 7. Mises à jour

1. `scripts/backup.sh` (obligatoire avant toute migration).
2. `git pull` sur une version étiquetée, lire CHANGELOG.md.
3. `studio build && studio up -d` : le service `migrate` applique les migrations avant que
   l'API et le worker ne redémarrent ; le worker termine ses jobs en cours (60 s de grâce)
   et les jobs interrompus sont repris sans resoumission.
4. Vérifier `readyz`, un job simulé, la page Finances.

**Retour arrière** : revenir à l'étiquette précédente et restaurer la sauvegarde de
l'étape 1 (les migrations ne sont pas réversibles automatiquement). Les versions d'images
tierces sont épinglées dans `compose.yaml` (`KEYCLOAK_VERSION` modifiable).

## 8. Passage en semi-production (serveur ou Mac mini permanent)

Liste de mise en service (go / no-go) :

- [ ] `.env` généré sur l'hôte cible, `STUDIO_ENV=semi-prod`, `ALLOW_SIMULATED=false`
- [ ] `studio -f compose.semiprod.yaml config -q` sans erreur ; `studio up -d` : tous services sains
- [ ] Compte administrateur créé, MFA enrôlée, compte d'amorçage Keycloak supprimé
- [ ] Sauvegarde exécutée **et restauration testée** sur une pile jetable
- [ ] `monitor.sh` planifié, notification reçue lors d'un essai (arrêter l'API 1 minute)
- [ ] Budgets mensuel, par job et de tests définis dans Finances ; seuil de confirmation défini
- [ ] Aucun port PostgreSQL/Redis/Keycloak exposé (`docker compose ps`, pare-feu)
- [ ] Accès distant par VPN ou décision explicite d'exposition publique
- [ ] Smoke test : connexion, projet, script généré, voix, rendu, export, déconnexion

**Dimensionnement** (CDC03 §3) : 8 Go conseillés ; sur 4 Go, `RENDER_CONCURRENCY=1`,
désactiver Redis (supprimer `REDIS_URL`) et réduire la mémoire de Keycloak
(`JAVA_OPTS_KC_HEAP=-Xmx512m`). Kubernetes n'est pas nécessaire : passer à un VPS plus grand
quand le disque dépasse 70 % durablement, que la mémoire dépasse 85 % ou que les rendus
attendent régulièrement plus de 10 minutes.
