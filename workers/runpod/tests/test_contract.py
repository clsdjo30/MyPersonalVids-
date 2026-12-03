"""Contrat worker ↔ studio (crates/providers/src/adapters/runpod.rs) avec le backend factice."""

import importlib
import json

import pytest

from studio_worker import fake, io as wio
from studio_worker.runtime import execute, load_family


def payload(store, task, **kw):
    """Même forme que `RunpodProvider::payload` côté Rust (champs absents = null)."""
    base = {
        "task": task, "job_id": "0b9a3c1e-0000-4000-8000-000000000001", "attempt": 1,
        "model": {"slug": "runpod-test", "version": "1", "params": None},
        "prompt": None, "negative_prompt": None, "text": None, "language": "fr", "voice_id": None,
        "speed": None, "emotion": None, "width": None, "height": None, "aspect": "9:16",
        "duration_s": None, "seed": 42, "scale": None, "image_url": None, "audio_url": None,
        "video_url": None, "reference_urls": [], "extra": {},
        "outputs": [{"key": "media/o/out.bin", "put_url": f"{store.base}/put/out?sig=abc", "mime": "application/octet-stream"}],
    }
    base.update(kw)
    return json.loads(json.dumps(base))


def test_image_generation_uploads_png(store):
    progress = []
    out = execute(load_family("image"), payload(store, "image_generation", prompt="un chat", outputs=[{"key": "media/o/a.png", "put_url": f"{store.base}/put/a?sig=1", "mime": "image/png"}]), progress.append)
    assert "error" not in out, out
    assert out["artifacts"] == [{"key": "media/o/a.png", "mime": "image/png"}]
    path, ctype, data = store.puts[0]
    assert path == "/put/a?sig=1" and ctype == "image/png" and data.startswith(b"\x89PNG")
    assert out["meta"]["simulated"] is True and out["meta"]["bytes"] == len(data)
    assert progress and all(0 <= p <= 99 for p in progress)


def test_rejects_invalid_input(store):
    out = execute(load_family("image"), {"task": "nope"})
    assert "validation" in out["error"]
    out = execute(load_family("image"), payload(store, "image_generation", width=10, height=10))
    assert "validation" in out["error"]


def test_rejects_task_of_another_family(store):
    out = execute(load_family("image"), payload(store, "transcription"))
    assert "invalid" in out["error"]


def test_voice_clone_downloads_sample_and_returns_voice_id(store):
    store.files["/in/sample.wav"] = fake.wav(4)
    out = execute(load_family("voice"), payload(store, "voice_clone", audio_url=f"{store.base}/in/sample.wav?sig=x", outputs=[]))
    assert out["json"]["voice_id"].startswith("zs:")
    assert out["artifacts"] == [] and store.puts == []


def test_tts_requires_text(store):
    out = execute(load_family("voice"), payload(store, "text_to_speech"))
    assert "texte requis" in out["error"]


def test_transcription_segments_shape(store):
    store.files["/in/a.wav"] = fake.wav(1)
    out = execute(load_family("transcribe"), payload(store, "transcription", audio_url=f"{store.base}/in/a.wav", outputs=[]))
    seg = out["segments"][0]
    assert isinstance(seg["start"], float) and isinstance(seg["end"], float) and seg["text"]
    assert out["text"]


def test_video_and_lipsync(store):
    store.files["/in/face.png"] = fake.png()
    store.files["/in/voice.wav"] = fake.wav(1)
    out = execute(load_family("video"), payload(store, "image_to_video", prompt="zoom", image_url=f"{store.base}/in/face.png"))
    assert out["artifacts"][0]["mime"] == "video/mp4"
    out = execute(load_family("lipsync"), payload(store, "talking_avatar", image_url=f"{store.base}/in/face.png", audio_url=f"{store.base}/in/voice.wav"))
    assert "error" not in out


def test_missing_input_media_is_reported(store):
    out = execute(load_family("matting"), payload(store, "background_removal", image_url=f"{store.base}/in/absent.png"))
    assert "HTTP 404" in out["error"]


def test_upload_retries_transient_errors(store):
    store.put_codes = [503, 500]
    out = execute(load_family("image"), payload(store, "image_generation", prompt="x"))
    assert "error" not in out and len(store.puts) == 1


def test_upload_does_not_retry_forbidden(store):
    store.put_codes = [403]
    out = execute(load_family("image"), payload(store, "image_generation", prompt="x"))
    assert "HTTP 403" in out["error"] and store.puts == []


def test_file_output_without_target_fails(store):
    out = execute(load_family("image"), payload(store, "image_generation", prompt="x", outputs=[]))
    assert "destination" in out["error"]


def test_only_http_urls_are_accepted(store):
    out = execute(load_family("image"), payload(store, "image_edit", prompt="x", image_url="file:///etc/passwd"))
    assert "invalide" in out["error"]
    out = execute(load_family("image"), payload(store, "image_generation", prompt="x", outputs=[{"key": "k", "put_url": "ftp://h/x", "mime": "image/png"}]))
    assert "validation" in out["error"]


def test_download_size_limit(store, tmp_path):
    store.files["/big"] = b"x" * 2048
    with pytest.raises(wio.TransferError, match="volumineux"):
        wio.download(f"{store.base}/big", tmp_path / "b", max_bytes=1024)


def test_model_params_fallback(store):
    from studio_worker.contract import JobInput

    j = JobInput.model_validate(payload(store, "image_generation", extra={"steps": 8}, model={"slug": "s", "params": {"steps": 4, "guidance": 3.5}}))
    assert j.param("steps") == 8 and j.param("guidance") == 3.5 and j.param("absent", 1) == 1
    assert j.size() == (768, 1344)


@pytest.mark.parametrize("name", sorted(fake.FAMILY_TASKS))
def test_real_families_declare_same_tasks(name, monkeypatch):
    """Les modules réels s'importent sans GPU ni poids et annoncent les mêmes tâches."""
    mod = importlib.import_module(f"studio_worker.families.{name}")
    assert set(mod.TASKS) == fake.FAMILY_TASKS[name]
    assert callable(mod.infer)
