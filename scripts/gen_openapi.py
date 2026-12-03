#!/usr/bin/env python3
"""Génère docs/openapi.yaml à partir de la table des routes ci-dessous.

La table est la source de vérité de la documentation ; le test
`crates/api/tests/openapi.rs` vérifie que chaque route déclarée dans le code y figure.
Usage : python3 scripts/gen_openapi.py
"""
import json, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent

# (méthode, chemin, tag, résumé, rôle minimal, corps (schéma) ou None, réponse)
R = []
def r(m, p, tag, summary, role="viewer", body=None, resp="Object", status="200"):
    R.append((m, p, tag, summary, role, body, resp, status))

# Système
r("get", "/healthz", "Système", "Vivacité du processus", role=None)
r("get", "/readyz", "Système", "Disponibilité (base, stockage)", role=None)
r("get", "/openapi.yaml", "Système", "Ce document", role=None)
r("get", "/info", "Système", "État de l'instance : files, workers, disque")
r("get", "/events", "Système", "Flux SSE des événements de jobs (reprise via Last-Event-ID)")
r("get", "/settings", "Système", "Réglages de l'utilisateur")
r("get", "/settings/{key}", "Système", "Lire un réglage")
r("put", "/settings/{key}", "Système", "Modifier un réglage", "operator", "Object")
r("get", "/audit", "Système", "Journal d'audit (sécurité, opérations sensibles)", "admin")
r("get", "/export", "Système", "Export JSON de toutes les données (portabilité)", "admin")
r("post", "/admin/maintenance", "Système", "Lancer la maintenance (rétention, baux, disque)", "admin")
# Authentification
r("get", "/auth/login", "Authentification", "Redirection vers Keycloak (Authorization Code + PKCE)", role=None, status="303")
r("get", "/auth/callback", "Authentification", "Retour Keycloak : création de la session", role=None, status="303")
r("post", "/auth/logout", "Authentification", "Fermer la session ; renvoie l'URL de déconnexion Keycloak")
r("get", "/auth/me", "Authentification", "Utilisateur courant, jeton CSRF, méthodes de connexion", role=None)
r("post", "/auth/dev-login", "Authentification", "Connexion de développement (désactivée en semi-production)", role=None, body="DevLogin")
# Jobs
r("get", "/jobs", "Jobs", "Lister les jobs (filtres project_id, status, kind)")
r("post", "/jobs", "Jobs", "Créer un job (202 + identifiant). En-tête Idempotency-Key accepté.", "operator", "JobRequest", "JobCreated", "202")
r("post", "/jobs/preview", "Jobs", "Estimer le coût et expliquer la sélection du modèle, sans rien créer", "viewer", "JobRequest", "JobPreview")
r("get", "/jobs/{id}", "Jobs", "Détail : job, modèle, sous-jobs, tentatives, coûts")
r("post", "/jobs/{id}/confirm", "Jobs", "Confirmer une dépense au-delà du seuil", "operator")
r("post", "/jobs/{id}/cancel", "Jobs", "Annuler (immédiat si non démarré, sinon demandé au worker)", "operator")
r("get", "/jobs/{id}/events", "Jobs", "Historique des événements du job")
r("post", "/video/jobs", "API vidéo (F13)", "Créer un job vidéo : image_to_video, text_to_video, talking_avatar, product_video", "operator", "VideoJob", "JobCreated", "202")
r("post", "/lipsync/jobs", "API lip-sync (F14)", "Synchroniser une vidéo ou une photo sur un audio", "operator", "LipSyncJob", "JobCreated", "202")
# Médias
r("get", "/assets", "Médias", "Bibliothèque (filtres project_id, kind, q)")
r("post", "/assets", "Médias", "Téléverser (multipart, champ file) : type réel, taille et durée contrôlés", "operator", "Multipart", "Object", "201")
r("get", "/assets/{id}", "Médias", "Métadonnées et utilisations")
r("patch", "/assets/{id}", "Médias", "Renommer, étiqueter, changer la rétention ou le projet", "operator", "Object")
r("delete", "/assets/{id}", "Médias", "Supprimer (refusé si utilisé par un acteur ou une voix)", "operator", status="204")
r("get", "/assets/{id}/content", "Médias", "Contenu en flux (Range supporté)")
r("post", "/assets/{id}/share", "Médias", "Lien signé temporaire", "operator")
r("get", "/public/media/{key}", "Liens signés", "Lecture via lien signé (exp, sig)", role=None)
r("put", "/public/upload/{key}", "Liens signés", "Écriture d'une sortie par un worker distant (exp, sig)", role=None, status="201")
# Contenu
r("get", "/scripts", "Contenu", "Scripts (dernière version de chaque lignée)")
r("post", "/scripts", "Contenu", "Créer un script ou une nouvelle version (lineage_id)", "operator", "Object", "Object", "201")
r("get", "/scripts/{id}", "Contenu", "Lire un script")
r("get", "/scripts/{id}/versions", "Contenu", "Historique des versions")
r("post", "/scripts/generate", "Contenu", "Générer un script depuis un brief (job)", "operator", "Generate", "JobCreated", "202")
r("post", "/hooks/generate", "Contenu", "Générer des accroches (job)", "operator", "Generate", "JobCreated", "202")
r("post", "/content/generate", "Contenu", "Générer un contenu (légende, description, calendrier…)", "operator", "Generate", "JobCreated", "202")
r("post", "/briefs/validate", "Contenu", "Valider un brief", role=None, body="Object")
# Personnages
r("get", "/actors/{id}/references", "Personnages", "Images de référence d'un acteur")
r("post", "/actors/{id}/references", "Personnages", "Ajouter une image de référence", "operator", "Object", status="204")
r("delete", "/actors/{id}/references/{asset_id}", "Personnages", "Retirer une référence", "operator", status="204")
r("post", "/actors/{id}/generate-reference", "Personnages", "Générer une image de référence cohérente (job)", "operator", "Object", "JobCreated", "202")
r("post", "/actors/{id}/new-version", "Personnages", "Nouvelle version de l'acteur (l'ancienne reste consultable)", "operator", status="201")
r("post", "/voices/clone", "Voix", "Cloner une voix (consentement obligatoire)", "operator", "Object", "JobCreated", "202")
r("post", "/voices/{id}/preview", "Voix", "Écouter un extrait (job TTS)", "operator", "Object", "JobCreated", "202")
# Production
r("post", "/pipelines/estimate", "Production", "Estimer la chaîne publicitaire complète", "viewer", "Pipeline")
r("post", "/pipelines", "Production", "Lancer la chaîne : script → voix → avatar → plans → montage → export", "operator", "Pipeline", "JobCreated", "202")
r("post", "/edits/{id}/render", "Montage", "Rendre un montage", "operator", "Object", "JobCreated", "202")
r("get", "/renders", "Montage", "Rendus")
r("get", "/renders/{id}", "Montage", "Détail d'un rendu (timeline, contrôle technique)")
r("post", "/renders/{id}/approve", "Montage", "Validation humaine du rendu", "operator")
r("post", "/renders/{id}/reframe", "Montage", "Variation de cadrage (autre ratio)", "operator", "Object", "JobCreated", "202")
r("post", "/campaigns/{id}/variants/generate", "Publicité", "Générer un lot de variantes A/B", "operator", "Object", "Object", "202")
r("get", "/campaigns/{id}/report", "Publicité", "Rapport A/B (organique, payant, qualité intrinsèque séparés)")
r("post", "/publications/{id}/approve", "Publication", "Approuver (droits vérifiés, divulgations)", "operator", "Object")
r("post", "/publications/{id}/schedule", "Publication", "Programmer une publication approuvée", "operator", "Object")
r("post", "/publications/{id}/cancel", "Publication", "Annuler", "operator")
r("post", "/publications/{id}/export", "Publication", "Export manuel : lien du fichier et légende", "operator")
# Catalogue
r("get", "/providers", "Catalogue", "Fournisseurs : configuration, activation, disjoncteur")
r("patch", "/providers/{id}", "Catalogue", "Activer, plafonner, marquer validé", "admin", "Object")
r("post", "/providers/{id}/health", "Catalogue", "Contrôle de disponibilité (sans dépense)", "admin")
r("get", "/models", "Catalogue", "Modèles (filtre capability)")
r("get", "/models/{id}", "Catalogue", "Détail et dernières exécutions")
r("patch", "/models/{id}", "Catalogue", "Modifier tarif, paramètres, activation (sans redéploiement)", "admin", "Object")
r("get", "/fx-rates", "Catalogue", "Taux de change vers la devise de référence")
r("put", "/fx-rates", "Catalogue", "Définir un taux", "admin", "Object")
r("post", "/catalog/reload", "Catalogue", "Réimporter config/catalog.yaml", "admin")
r("get", "/runpod/endpoints", "RunPod", "Endpoints RunPod du compte", "admin")
r("post", "/runpod/endpoints", "RunPod", "Créer un endpoint (workers min 0, confirmation explicite)", "admin", "Object")
r("patch", "/runpod/endpoints/{id}", "RunPod", "Modifier un endpoint (confirmation explicite)", "admin", "Object")
r("get", "/runpod/endpoints/{id}/health", "RunPod", "Santé d'un endpoint", "admin")
# Évaluation & finances
r("get", "/benchmarks", "Benchmarks", "Benchmarks")
r("post", "/benchmarks", "Benchmarks", "Créer un benchmark (plafond de dépense obligatoire)", "admin", "Object", "Object", "202")
r("get", "/benchmarks/{id}", "Benchmarks", "Détail (à l'aveugle tant que la notation n'est pas terminée)")
r("post", "/benchmarks/{id}/runs/{run}/score", "Benchmarks", "Note humaine à l'aveugle", "operator", "Object", status="204")
r("get", "/finance/dashboard", "Finances", "Tableau de bord : réel, en attente, réservé, ventilations")
r("get", "/finance/ledger", "Finances", "Écritures du journal des coûts")
r("get", "/finance/ledger.csv", "Finances", "Export CSV du journal des coûts")
r("get", "/finance/anomalies", "Finances", "Écarts estimation / coût réel")
r("post", "/finance/invoices", "Finances", "Ajustement depuis une facture fournisseur", "admin", "Object", "Object", "201")

CRUD = [("brands", "Marques"), ("products", "Produits"), ("projects", "Projets"), ("voices", "Voix"), ("actors", "Personnages"),
        ("edits", "Montage"), ("campaigns", "Publicité"), ("ad-variants", "Publicité"), ("calendar", "Calendrier"),
        ("publications", "Publication"), ("metrics", "Performances"), ("budgets", "Finances")]
for path, tag in CRUD:
    w = "admin" if path == "budgets" else "operator"
    r("get", f"/{path}", tag, f"Lister ({path})")
    r("post", f"/{path}", tag, f"Créer ({path})", w, "Object", "Object", "201")
    r("get", f"/{path}/{{id}}", tag, f"Lire ({path})")
    r("patch", f"/{path}/{{id}}", tag, f"Modifier ({path})", w, "Object")
    r("delete", f"/{path}/{{id}}", tag, f"Supprimer ({path})", w, status="204")

SCHEMAS = {
    "Object": {"type": "object", "additionalProperties": True},
    "Error": {"type": "object", "properties": {"error": {"type": "object", "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "details": {}}}}},
    "DevLogin": {"type": "object", "properties": {"role": {"type": "string", "enum": ["admin", "operator", "viewer"]}}},
    "Constraints": {"type": "object", "properties": {
        "max_cost_micros": {"type": "integer", "description": "Plafond du job (micro-unités de la devise de référence)"},
        "commercial_use": {"type": "boolean"}, "min_quality": {"type": "number"},
        "allow_fallback": {"type": "boolean", "default": True}, "is_test": {"type": "boolean"},
        "provider_ids": {"type": "array", "items": {"type": "string"}}}},
    "JobRequest": {"type": "object", "required": ["kind"], "properties": {
        "kind": {"type": "string", "enum": ["script_generate", "hooks_generate", "content_generate", "translate", "image_generate", "actor_image", "tts", "voice_clone", "lip_sync", "talking_avatar", "image_to_video", "text_to_video", "product_video", "transcribe", "upscale", "remove_background", "music", "sound_effect", "quality_judge", "render"]},
        "input": {"type": "object", "description": "prompt, text, language, voice_ref, image_asset_id, audio_asset_id, video_asset_id, width, height, duration_s, seed, extra… (les URLs externes sont ignorées)"},
        "constraints": {"$ref": "#/components/schemas/Constraints"},
        "mode": {"type": "string", "enum": ["economic", "balanced", "quality", "manual"]},
        "model_id": {"type": "string", "format": "uuid"}, "project_id": {"type": "string", "format": "uuid"},
        "priority": {"type": "integer", "minimum": -10, "maximum": 10}, "confirmed": {"type": "boolean"},
        "idempotency_key": {"type": "string", "maxLength": 200}}},
    "Job": {"type": "object", "properties": {
        "id": {"type": "string", "format": "uuid"}, "kind": {"type": "string"},
        "status": {"type": "string", "enum": ["awaiting_confirmation", "queued", "running", "waiting_provider", "succeeded", "failed", "canceled"]},
        "progress": {"type": "integer"}, "estimated_micros": {"type": "integer"}, "currency": {"type": "string"},
        "output": {"type": "object"}, "error": {"type": "object"}, "created_at": {"type": "string", "format": "date-time"}}},
    "JobCreated": {"type": "object", "properties": {"job": {"$ref": "#/components/schemas/Job"}, "created": {"type": "boolean"},
        "needs_confirmation": {"type": "boolean"}, "budget_alert": {"type": "boolean"}, "selection": {"type": "object"}}},
    "JobPreview": {"type": "object", "properties": {"estimate_micros": {"type": "integer"}, "currency": {"type": "string"},
        "needs_confirmation": {"type": "boolean"}, "confirm_threshold_micros": {"type": "integer"}, "selection": {"type": "object"}}},
    "VideoJob": {"type": "object", "properties": {"mode": {"type": "string", "enum": ["image_to_video", "text_to_video", "talking_avatar", "product_video"]},
        "prompt": {"type": "string"}, "image_asset_id": {"type": "string", "format": "uuid"}, "audio_asset_id": {"type": "string", "format": "uuid"},
        "duration_s": {"type": "number"}, "aspect": {"type": "string", "example": "9:16"}, "model_id": {"type": "string", "format": "uuid"},
        "constraints": {"$ref": "#/components/schemas/Constraints"}, "confirmed": {"type": "boolean"}, "project_id": {"type": "string", "format": "uuid"}}},
    "LipSyncJob": {"type": "object", "required": ["audio_asset_id"], "properties": {"audio_asset_id": {"type": "string", "format": "uuid"},
        "video_asset_id": {"type": "string", "format": "uuid"}, "image_asset_id": {"type": "string", "format": "uuid"}, "actor_id": {"type": "string", "format": "uuid"},
        "model_id": {"type": "string", "format": "uuid"}, "constraints": {"$ref": "#/components/schemas/Constraints"}, "confirmed": {"type": "boolean"}}},
    "Generate": {"type": "object", "required": ["brief"], "properties": {"project_id": {"type": "string", "format": "uuid"}, "brief": {"type": "object"},
        "count": {"type": "integer"}, "content_type": {"type": "string"}, "instructions": {"type": "string"}, "model_id": {"type": "string", "format": "uuid"}}},
    "Pipeline": {"type": "object", "required": ["project_id", "brief"], "properties": {"project_id": {"type": "string", "format": "uuid"}, "brief": {"type": "object"},
        "actor_id": {"type": "string", "format": "uuid"}, "avatar_image_asset_id": {"type": "string", "format": "uuid"}, "voice_ref": {"type": "string", "format": "uuid"},
        "product_image_asset_id": {"type": "string", "format": "uuid"}, "broll": {"type": "boolean"}, "subtitles": {"type": "boolean"}, "ai_label": {"type": "boolean"},
        "music_asset_id": {"type": "string", "format": "uuid"}, "logo_asset_id": {"type": "string", "format": "uuid"}, "aspect": {"type": "string"}, "confirmed": {"type": "boolean"}}},
}

def op(m, p, tag, summary, role, body, resp, status):
    o = {"tags": [tag], "summary": summary, "operationId": (m + p.replace("/", "_").replace("{", "").replace("}", "").replace("-", "_").replace(".", "_")).strip("_")}
    params = [{"name": x.strip("{}"), "in": "path", "required": True, "schema": {"type": "string"}} for x in p.split("/") if x.startswith("{")]
    if params:
        o["parameters"] = params
    if role is None:
        o["security"] = []
    else:
        o["description"] = f"Rôle minimal : {role}."
    if body == "Multipart":
        o["requestBody"] = {"required": True, "content": {"multipart/form-data": {"schema": {"type": "object", "properties": {"file": {"type": "string", "format": "binary"}, "project_id": {"type": "string"}, "tags": {"type": "string"}, "retention": {"type": "string", "enum": ["keep", "draft", "intermediate"]}}}}}}
    elif body:
        o["requestBody"] = {"required": True, "content": {"application/json": {"schema": {"$ref": f"#/components/schemas/{body}"}}}}
    resps = {}
    if status == "204":
        resps["204"] = {"description": "Succès"}
    elif status == "303":
        resps["303"] = {"description": "Redirection"}
    else:
        resps[status] = {"description": "Succès", "content": {"application/json": {"schema": {"$ref": f"#/components/schemas/{resp}"}}}}
    for c, d in [("401", "Non authentifié"), ("403", "Rôle, CSRF ou origine refusés"), ("404", "Introuvable ou appartenant à un autre utilisateur"), ("409", "Conflit (état, budget dépassé)"), ("422", "Données invalides"), ("429", "Trop de requêtes")]:
        if role is None and c in ("401", "403"):
            continue
        resps[c] = {"description": d, "content": {"application/json": {"schema": {"$ref": "#/components/schemas/Error"}}}}
    o["responses"] = resps
    return o

paths = {}
for row in R:
    m, p = row[0], row[1]
    paths.setdefault(p, {})[m] = op(*row)

doc = {
    "openapi": "3.1.0",
    "info": {"title": "Studio de production audiovisuelle IA — API", "version": "0.1.0",
             "description": "API interne (interface web, session + CSRF) et externe (Bearer Keycloak). Montants en micro-unités (1 € = 1 000 000). Les jobs sont asynchrones : 202 + identifiant, puis suivi par GET /jobs/{id} ou par le flux SSE /events."},
    "servers": [{"url": "/api/v1"}],
    "security": [{"bearer": []}, {"session": []}],
    "components": {
        "securitySchemes": {
            "bearer": {"type": "http", "scheme": "bearer", "bearerFormat": "JWT", "description": "Jeton Keycloak (audience studio-api) ; client credentials pour les intégrations."},
            "session": {"type": "apiKey", "in": "cookie", "name": "__Host-studio_session", "description": "Session navigateur ; en-tête X-CSRF-Token requis pour les écritures."},
        },
        "schemas": SCHEMAS,
    },
    "paths": dict(sorted(paths.items())),
}

def to_yaml(v, ind=0):
    sp = "  " * ind
    if isinstance(v, dict):
        if not v:
            return "{}"
        out = []
        for k, x in v.items():
            key = json.dumps(k, ensure_ascii=False) if (not str(k).replace("_", "").replace("-", "").isalnum() or str(k).isdigit()) else k
            if isinstance(x, (dict, list)) and x:
                out.append(f"{sp}{key}:\n{to_yaml(x, ind + 1)}")
            else:
                out.append(f"{sp}{key}: {to_yaml(x, ind + 1)}")
        return "\n".join(out)
    if isinstance(v, list):
        if not v:
            return "[]"
        out = []
        for x in v:
            if isinstance(x, (dict, list)) and x:
                inner = to_yaml(x, ind + 1).lstrip()
                out.append(f"{sp}- {inner}")
            else:
                out.append(f"{sp}- {to_yaml(x, ind + 1)}")
        return "\n".join(out)
    return json.dumps(v, ensure_ascii=False)

(ROOT / "docs" / "openapi.yaml").write_text("# Généré par scripts/gen_openapi.py — ne pas modifier à la main.\n" + to_yaml(doc) + "\n", encoding="utf-8")
print(f"{len(R)} opérations, {len(paths)} chemins")
