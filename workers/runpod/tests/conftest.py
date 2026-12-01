import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))


class Store:
    """Faux stockage S3 : GET de médias d'entrée, PUT des sorties (codes de réponse scriptables)."""

    def __init__(self):
        self.files: dict[str, bytes] = {}
        self.puts: list[tuple[str, str, bytes]] = []
        self.put_codes: list[int] = []


@pytest.fixture
def store():
    s = Store()

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def do_GET(self):
            body = s.files.get(self.path.split("?")[0])
            self.send_response(200 if body is not None else 404)
            self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers()
            self.wfile.write(body or b"")

        def do_PUT(self):
            n = int(self.headers.get("Content-Length", 0))
            data = self.rfile.read(n)
            code = s.put_codes.pop(0) if s.put_codes else 200
            if code == 200:
                s.puts.append((self.path, self.headers.get("Content-Type"), data))
            self.send_response(code)
            self.send_header("Content-Length", "0")
            self.end_headers()

    srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
    t = threading.Thread(target=srv.serve_forever, daemon=True)
    t.start()
    s.base = f"http://127.0.0.1:{srv.server_address[1]}"
    yield s
    srv.shutdown()


@pytest.fixture(autouse=True)
def fake_backend(monkeypatch):
    monkeypatch.setenv("STUDIO_WORKER_FAKE", "1")
    monkeypatch.setattr("time.sleep", lambda _s: None)
