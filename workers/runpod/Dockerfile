# Image d'un worker RunPod Serverless (une par famille) — linux/amd64 uniquement (GPU NVIDIA).
#   docker buildx build --platform linux/amd64 --build-arg FAMILY=image -t <registre>/studio-worker-image:0.1.0 workers/runpod
# Familles : image, matting, voice, video, lipsync, transcribe.
# Les poids ne sont pas inclus : ils sont téléchargés au premier démarrage dans le volume réseau
# RunPod (HF_HOME=/runpod-volume/hf), puis réutilisés par les démarrages à froid suivants.
ARG BASE=pytorch/pytorch:2.8.0-cuda12.8-cudnn9-runtime
FROM ${BASE}
ARG FAMILY
ARG LATENTSYNC_REF=main
RUN test -n "$FAMILY" \
 && apt-get update && apt-get install -y --no-install-recommends ffmpeg git libgl1 libglib2.0-0 \
 && rm -rf /var/lib/apt/lists/*
ENV PYTHONUNBUFFERED=1 PIP_NO_CACHE_DIR=1 HF_HOME=/runpod-volume/hf HF_HUB_ENABLE_HF_TRANSFER=0 \
    STUDIO_WORKER_FAMILY=${FAMILY}
WORKDIR /app
COPY requirements ./requirements
RUN pip install -r requirements/${FAMILY}.txt
# LatentSync : code source épinglé (LATENTSYNC_REF) et dépendances du projet.
RUN if [ "$FAMILY" = "lipsync" ]; then \
      git clone --depth 1 --branch "$LATENTSYNC_REF" https://github.com/bytedance/LatentSync.git /opt/LatentSync \
      && pip install -r /opt/LatentSync/requirements.txt; \
    fi
COPY studio_worker ./studio_worker
RUN useradd --uid 10001 --create-home worker
USER worker
CMD ["sh", "-c", "exec python -m studio_worker.runtime \"$STUDIO_WORKER_FAMILY\""]
