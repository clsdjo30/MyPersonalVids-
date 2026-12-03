# Contrats des API fournisseurs (relevés le 2026-12-01)

Relevés sur les documentations officielles, à revérifier avant toute validation réelle.
Points non confirmés signalés par ⚠.

## RunPod Serverless (exécution)
- Base `https://api.runpod.ai/v2/{ENDPOINT_ID}` ; en-tête `authorization: <RUNPOD_API_KEY>` (clé brute).
- `POST /run` (charge ≤ 10 Mo, résultat conservé 30 min) → `{id, status: IN_QUEUE}` ; `POST /runsync`.
- `GET /status/{id}` → `{id, status, delayTime, executionTime, output, error?}` (ms).
- `POST /cancel/{id}`, `POST /retry/{id}` (FAILED/TIMED_OUT), `POST /purge-queue`, `GET /health`
  (`jobs{completed,failed,inProgress,inQueue,retried}`, `workers{idle,running}`).
- États : IN_QUEUE, IN_PROGRESS, COMPLETED, FAILED, CANCELLED, TIMED_OUT.

## RunPod REST v1 (gestion)
- Base `https://rest.runpod.io/v1`, `Authorization: Bearer <clé>`.
- `GET /endpoints`, `POST /endpoints`, `PATCH /endpoints/{id}`, `POST /templates`.
- Champs : `name, templateId, gpuTypeIds[], gpuCount, workersMin, workersMax, idleTimeout (1–3600 s),
  executionTimeoutMs, flashboot, networkVolumeId, scalerType (QUEUE_DELAY|REQUEST_COUNT), scalerValue`.
- Template : `name, imageName, isServerless: true, containerDiskInGb, env{}`.
- GPU : "NVIDIA A40", "NVIDIA RTX A6000", "NVIDIA GeForce RTX 4090", "NVIDIA L4", "NVIDIA RTX A5000",
  "NVIDIA GeForce RTX 3090", "NVIDIA L40S", "NVIDIA L40", "NVIDIA RTX 6000 Ada Generation"…
- ⚠ schéma de création non lu intégralement ; une API v2 (`api.runpod.io/v2/serverless`) existe.

## fal.ai (file d'attente)
- `Authorization: Key $FAL_KEY` ; `POST https://queue.fal.run/{model_id}` →
  `{request_id, response_url, status_url, cancel_url, queue_position}`.
- Utiliser `status_url` / `response_url` / `cancel_url` renvoyés (chemins `{owner}/{app}` seulement).
- Statuts IN_QUEUE / IN_PROGRESS / COMPLETED (échec = COMPLETED + `error`). Annulation `PUT cancel_url`.
- Modèles : `fal-ai/flux-2` (`prompt, image_size, seed` → `images[].url`),
  `fal-ai/kling-video/v4/image-to-video` (`start_image_url, prompt, duration 3–30`),
  `fal-ai/veo3.1/image-to-video` (`image_url, duration "4s|6s|8s", aspect_ratio`), `fal-ai/veo3`,
  `bytedance/seedance-2.0/image-to-video` (`image_url, duration "4"–"15", aspect_ratio`),
  `fal-ai/infinitalk` (`image_url, audio_url, prompt, num_frames, resolution`),
  `fal-ai/sync-lipsync/v2` (`video_url, audio_url, model`). Sorties vidéo `{video:{url}}`.

## Replicate
- `Authorization: Bearer` ; `POST /v1/models/{owner}/{name}/predictions` `{input}` ;
  `GET /v1/predictions/{id}` (starting|processing|succeeded|failed|canceled, `output`, `error`,
  `metrics.predict_time`) ; `POST /v1/predictions/{id}/cancel`. Fichiers de sortie : URL HTTPS avec
  authentification, supprimés après 1 h.

## HeyGen
- `x-api-key`. v3 : `POST https://api.heygen.com/v3/videos`
  `{type: "image", image: {type: "url", url}, audio_url}` → `data.video_id` ;
  `GET /v3/videos/{id}` → `status, video_url, duration, failure_code, failure_message`.
- v2 (talking photo) : upload `POST https://upload.heygen.com/v1/talking_photo`, génération
  `POST /v2/video/generate`, statut `GET /v1/video_status.get?video_id=`.

## ElevenLabs
- `xi-api-key`. TTS `POST /v1/text-to-speech/{voice_id}?output_format=mp3_44100_128`
  `{text, model_id, voice_settings{stability, similarity_boost, style, use_speaker_boost, speed}, seed}`.
  Modèles : eleven_v4, eleven_v4_turbo, eleven_v3, eleven_multilingual_v2, eleven_flash_v2_5.
- Clonage instantané `POST /v1/voices/add` (multipart `name`, `files`) → `voice_id`.
- Bruitages `POST /v1/sound-generation` `{text, duration_seconds 0.5–30}` ;
  musique `POST /v1/music` `{prompt, music_length_ms, model_id: music_v2_5}`.

## OpenAI
- TTS `POST /v1/audio/speech` (gpt-4o-mini-tts…) ⚠ modèles TTS dépréciés au 2027-01-06.
- Transcription `POST /v1/audio/transcriptions` `whisper-1` + `verbose_json` + segments
  ⚠ arrêt 2027-02-26 ; `gpt-transcribe` horodatage non documenté.
- Images `POST /v1/images/generations` (`gpt-image-2`…, sortie `b64_json`) ; gpt-image-1 arrêté.
- `POST /v1/chat/completions` toujours supporté (Responses recommandé).
