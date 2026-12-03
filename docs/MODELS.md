# Modèles et moteurs IA

Source de vérité à l'exécution : la base (`providers`, `models`), modifiable depuis l'écran
**Modèles**. `config/catalog.yaml` initialise les entrées absentes. Tarifs relevés le
2026-12-01 sur les pages publiques des fournisseurs : **indicatifs**, à confirmer avant
activation (ils se corrigent dans l'interface sans redéploiement).

## Maturité

| Statut | Sens | Modèles concernés aujourd'hui |
|---|---|---|
| `simulated` | Fournisseur `mock` : vrais fichiers, contenu factice, coût fictif | mock-* |
| `integrated` | Adaptateur écrit, testé contre un serveur simulé reproduisant l'API officielle ; aucun appel réel | OpenAI, ElevenLabs, fal.ai, Replicate, HeyGen, RunPod, Ollama |
| `validated` | Au moins un appel réel réussi, consigné en base (coût et qualité observés) | aucun (aucune dépense autorisée à ce jour) |

Les moteurs locaux `espeak-ng` et Lanczos (FFmpeg) fonctionnent réellement, gratuitement,
mais ne visent que les brouillons.

## Catalogue initial

| Capacité | Local / gratuit | RunPod (auto-hébergé) | Commercial |
|---|---|---|---|
| Texte, scripts, traduction, juge qualité | Ollama Llama 3.2 3B, Qwen 2.5 7B | — | OpenAI GPT-5 mini |
| Image | — | FLUX.1 [schnell] | gpt-image-2, FLUX.2 (fal), FLUX.1 schnell (Replicate) |
| Retouche d'image | — | FLUX.1 [schnell] img2img (worker) | gpt-image-2 |
| Détourage, agrandissement | Lanczos (FFmpeg) | BiRefNet, Swin2SR ×4 | — |
| Synthèse vocale | espeak-ng | F5-TTS | ElevenLabs Multilingual v2 / v3 / Flash v2.5, gpt-4o-mini-tts |
| Clonage vocal (consentement obligatoire) | — | F5-TTS zero-shot (ADR-021) | ElevenLabs clonage instantané |
| Musique, bruitages | — | — | ElevenLabs Music, SFX |
| Image→vidéo, texte→vidéo | — | Wan 2.2 TI2V-5B | Kling v4, Veo 3.1, Seedance 2.0 (via fal.ai) |
| Avatar parlant | — | LatentSync sur image fixe | InfiniteTalk (fal.ai), HeyGen Photo Avatar |
| Lip-sync | — | LatentSync | sync. lipsync v2 (fal.ai) |
| Transcription | — | faster-whisper large-v3 | whisper-1 |

Kling, Veo et Seedance passent par fal.ai (une seule clé, file d'attente unifiée, tarifs à
la seconde) plutôt que par leurs API directes : moins d'intégrations à maintenir, et
l'adaptateur fal.ai accepte tout nouveau modèle par simple ajout au catalogue
(`field_map` des paramètres).

## Analyse des modèles ouverts (AI-04)

| Modèle | Licence (poids) | Usage commercial | GPU conseillé | Retenu | Remarques |
|---|---|---|---|---|---|
| FLUX.1 [schnell] | Apache-2.0 | oui | 24 Go (RTX 4090) | oui | 4 étapes, rapide ; FLUX.1 [dev] exclu (licence non commerciale) |
| ComfyUI | GPL-3.0 (outil) | oui (outil) | — | non | Orchestrateur de graphes ; on appelle directement diffusers pour un contrat simple et versionné |
| Wan 2.2 TI2V-5B | Apache-2.0 | oui | 48 Go (L40S) | oui | 720p 24 i/s, texte et image→vidéo dans un seul modèle ; 5 s par génération |
| InfiniteTalk | Apache-2.0 (code) | à vérifier selon les poids de base | 48–80 Go | via fal.ai | Avatar parlant longue durée ; auto-hébergement plus lourd que LatentSync |
| MuseTalk 1.5 | MIT (code), poids sous licences tierces | à vérifier | 24 Go | non (repli) | Lip-sync temps réel 256 px, qualité inférieure à LatentSync |
| LatentSync | Apache-2.0 | oui | 24–48 Go | oui | Lip-sync par diffusion latente, bonne netteté de la bouche |
| Chatterbox | MIT | oui | 8–16 Go | à évaluer | TTS expressif, multilingue récent ; candidat de remplacement de F5-TTS pour l'usage commercial |
| F5-TTS | MIT (code), CC-BY-NC-4.0 (poids) | **non** | 8–16 Go (L4) | oui, marqué non commercial | Clonage zero-shot de qualité ; l'orchestrateur l'exclut quand `commercial_use` est activé dans les réglages |
| Whisper / faster-whisper large-v3 | MIT | oui | 8–16 Go | oui | Transcription horodatée, sous-titres |
| BiRefNet | MIT | oui | 8 Go | oui | Détourage haute résolution |

## Benchmarks

Écran **Comparateur** : mêmes entrées, répétitions, notation automatique et humaine à
l'aveugle selon les grilles du CDC01 §6 (avatar : identité 30 %, mouvements 25 %,
lip-sync 25 %, brief/artefacts 20 % ; seuil 75 ; rejet bloquant). Un benchmark payant exige
un plafond explicite. Un modèle sans échantillons suffisants n'est jamais promu
automatiquement par les modes économique, équilibré ou qualité.
