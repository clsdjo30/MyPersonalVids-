# Workers RunPod Serverless

Un handler Python par famille de modèles (ADR-017), tous construits sur le même socle
`studio_worker` : validation de l'entrée (pydantic), récupération des médias par URL
pré-signée, inférence, téléversement de la sortie par URL pré-signée PUT, sortie normalisée.
Le worker ne possède **aucune clé** : ni stockage, ni fournisseur.

| Famille (`FAMILY`) | Tâches | Modèle par défaut | Licence des poids |
|---|---|---|---|
| `image` | image_generation, image_edit | FLUX.1 [schnell] | Apache-2.0 |
| `matting` | background_removal, upscale | BiRefNet, Swin2SR ×4 | MIT, Apache-2.0 |
| `voice` | text_to_speech, voice_clone (zero-shot) | F5-TTS | CC-BY-NC-4.0 (non commercial) |
| `video` | image_to_video, text_to_video | Wan 2.2 TI2V-5B | Apache-2.0 |
| `lipsync` | lip_sync, talking_avatar | LatentSync | Apache-2.0 |
| `transcribe` | transcription | faster-whisper large-v3 | MIT |

## Maturité

- **Contrat** : testé (`pytest`, 20 tests) avec un backend factice et un faux stockage S3,
  sur la forme exacte produite par `RunpodProvider::payload` côté Rust.
- **Inférence GPU** : *intégrée, non validée*. Aucun GPU n'est disponible dans
  l'environnement de développement et aucun appel RunPod n'a été fait (dépense interdite sans
  autorisation). La validation se fait avec `DEPLOYMENT.md` § RunPod, endpoint par
  endpoint, avec 0 worker actif et un plafond de budget ; le modèle passe alors à `validated`
  dans le catalogue.

## Tests

```bash
cd workers/runpod
python3 -m pip install -e '.[test]'
python3 -m pytest -q
```

## Construction (amd64, GPU NVIDIA)

```bash
docker buildx build --platform linux/amd64 --build-arg FAMILY=image \
  -t <registre>/studio-worker-image:0.1.0 workers/runpod
```

Les poids sont téléchargés au premier démarrage dans le volume réseau RunPod
(`HF_HOME=/runpod-volume/hf`). Pour LatentSync, épingler `LATENTSYNC_REF` sur une version
publiée et placer `checkpoints/latentsync_unet.pt` et `checkpoints/whisper/tiny.pt` dans
`/opt/LatentSync/checkpoints` (volume monté). Pour F5-TTS en français, renseigner
`F5_CKPT_FILE` et `F5_VOCAB_FILE` (affinage français) ; sinon le modèle de base est utilisé.

## Exécution locale sans GPU (factice)

```bash
STUDIO_WORKER_FAKE=1 python3 -c "from studio_worker.runtime import execute, load_family; print(execute(load_family('transcribe'), {'task':'transcription'}))"
```
