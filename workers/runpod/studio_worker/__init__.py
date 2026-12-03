"""Socle commun des workers RunPod du studio (ADR-017).

Contrat (docs/PROVIDER_CONTRACTS.md, crates/providers/src/adapters/runpod.rs) :

entrée  ``{"input": {task, job_id, attempt, model{slug,version,params}, prompt, negative_prompt,
          text, language, voice_id, speed, emotion, width, height, aspect, duration_s, seed,
          scale, image_url, audio_url, video_url, reference_urls[], extra{}, outputs[{key,put_url,mime}]}}``
sortie  ``{artifacts[{key,mime}], text?, json?, segments?[{start,end,text}], meta{}}`` ou ``{error}``

Le worker ne détient aucune clé de stockage : il lit les médias par URL pré-signée GET et
écrit ses sorties par URL pré-signée PUT fournies par le studio.
"""

__all__ = ["contract", "io", "runtime"]
