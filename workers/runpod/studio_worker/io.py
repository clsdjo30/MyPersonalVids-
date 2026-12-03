"""Téléchargement des médias d'entrée et téléversement des sorties par URL pré-signée."""

from __future__ import annotations

import os
import time
from pathlib import Path
from urllib.parse import urlparse

import requests

MAX_DOWNLOAD = int(os.environ.get("STUDIO_WORKER_MAX_DOWNLOAD_MB", "1024")) * 1024 * 1024
TIMEOUT = (10, 300)


class TransferError(RuntimeError):
    pass


def _check_url(url: str) -> None:
    p = urlparse(url)
    if p.scheme not in ("https", "http") or not p.netloc:
        raise TransferError("URL de média invalide")


def download(url: str, dest: Path, max_bytes: int = MAX_DOWNLOAD) -> Path:
    """Télécharge `url` vers `dest` en bornant la taille (protection mémoire/disque)."""
    _check_url(url)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with requests.get(url, stream=True, timeout=TIMEOUT) as r:
        if r.status_code != 200:
            raise TransferError(f"téléchargement refusé (HTTP {r.status_code})")
        n = 0
        with open(dest, "wb") as f:
            for chunk in r.iter_content(1 << 20):
                n += len(chunk)
                if n > max_bytes:
                    raise TransferError("média trop volumineux")
                f.write(chunk)
    return dest


def upload(path: Path, put_url: str, mime: str, retries: int = 3) -> None:
    """PUT du fichier vers l'URL pré-signée, avec reprises sur erreurs transitoires."""
    _check_url(put_url)
    size = path.stat().st_size
    last: Exception | None = None
    for attempt in range(retries):
        try:
            with open(path, "rb") as f:
                r = requests.put(put_url, data=f, headers={"Content-Type": mime, "Content-Length": str(size)}, timeout=TIMEOUT)
            if 200 <= r.status_code < 300:
                return
            if r.status_code < 500 and r.status_code != 429:
                raise TransferError(f"téléversement refusé (HTTP {r.status_code})")
            last = TransferError(f"téléversement : HTTP {r.status_code}")
        except requests.RequestException as e:
            last = e
        time.sleep(2 ** attempt)
    raise TransferError(f"téléversement impossible : {last}")
