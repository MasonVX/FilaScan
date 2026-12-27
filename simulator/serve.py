#!/usr/bin/env python3
"""Serve the local FilaScan simulator and bridge browser actions to its Rust UI."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
from threading import Lock
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.request import Request, urlopen


SIMULATOR_DIR = Path(__file__).resolve().parent
IMAGE_DIR = SIMULATOR_DIR / ".images"
PRODUCT_IMAGES = {
    "bambu.jpg": (
        "https://bambu-lab-jp.myshopify.com/cdn/shop/products/"
        "PLA-Basic_Black_e33768fd-c87a-4b2d-a3f7-0b3afc81f13f_240x.png?v=1770630026"
    ),
    "prusament.jpg": (
        "https://www.prusa3d.com/cdn-cgi/image/width=400,format=auto,quality=85/"
        "content/images/product/c05d2e52-b362-4c8e-847a-6615aec730b3.jpg"
    ),
}
MAX_IMAGE = 512 * 1024
MAX_BODY = 16 * 1024
ALLOWED_ACTIONS = {
    "snapshot",
    "language",
    "mode",
    "tag",
    "printer",
    "fault",
    "reset",
    "tap",
    "swipe",
    "updatefailure",
    "review",
    "webwrite",
}
ALLOWED_VALUES = {
    "mode": {"online", "sticker", "legacy", "offline", "basic", "checking", "nowifi", "denied"},
    "language": {"de", "en"},
    "tag": {"none", "bambu", "prusament", "ntag", "locked", "location"},
    "printer": {"ready","busy","offline","timeout","missing","denied","confirmed","unconfigured","removed"},
    "fault": {"none", "interrupted", "swap", "readback", "binding"},
}


def cache_product_images() -> None:
    for name, url in PRODUCT_IMAGES.items():
        path = IMAGE_DIR / name
        if path.is_file():
            continue
        try:
            request = Request(url, headers={"Accept": "image/jpeg", "User-Agent": "FilaScan-Simulator/1.0"})
            with urlopen(request, timeout=4) as response:
                data = response.read(MAX_IMAGE + 1)
            if len(data) > MAX_IMAGE or not data.startswith(b"\xff\xd8"):
                raise ValueError("kein unterstütztes JPEG-Produktbild")
            IMAGE_DIR.mkdir(exist_ok=True)
            path.write_bytes(data)
        except (OSError, ValueError) as error:
            print(f"Produktbild {name} nicht verfügbar: {error}", file=sys.stderr)


class SimulatorBridge:
    def __init__(self, binary: Path) -> None:
        self.process = subprocess.Popen(
            [str(binary)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=None,
            text=True,
            encoding="utf-8",
            bufsize=1,
            env={**os.environ, "FILASCAN_SIMULATOR_IMAGES": str(IMAGE_DIR)},
        )
        self.lock = Lock()

    def command(self, value: dict) -> dict:
        with self.lock:
            if self.process.poll() is not None:
                raise RuntimeError(f"Simulator-Prozess beendet (Code {self.process.returncode})")
            assert self.process.stdin is not None
            assert self.process.stdout is not None
            self.process.stdin.write(json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n")
            self.process.stdin.flush()
            line = self.process.stdout.readline()
            if not line:
                raise RuntimeError("Simulator hat keine Antwort gesendet")
            try:
                state = json.loads(line)
            except json.JSONDecodeError as error:
                raise RuntimeError("Simulator hat ungültiges JSON gesendet") from error
            if not isinstance(state, dict):
                raise RuntimeError("Simulator-Antwort muss ein JSON-Objekt sein")
            return state

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path, help="Pfad zum Rust-Simulator")
    parser.add_argument("--port", type=int, default=8788, help="HTTP-Port (Standard: 8788)")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    binary = args.binary.expanduser().resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        print(f"Simulator-Binary fehlt oder ist nicht ausführbar: {binary}", file=sys.stderr)
        return 2
    if not 1 <= args.port <= 65535:
        print("Port muss zwischen 1 und 65535 liegen", file=sys.stderr)
        return 2

    cache_product_images()
    bridge = SimulatorBridge(binary)

    class Handler(BaseHTTPRequestHandler):
        server_version = "FilaScanSimulator/1.0"

        def log_message(self, fmt: str, *args: object) -> None:
            print(f"{self.address_string()} - {fmt % args}", file=sys.stderr)

        def _local_request(self) -> bool:
            host = self.headers.get("Host", "")
            if host not in {f"localhost:{args.port}", f"127.0.0.1:{args.port}"}:
                self.send_error(403, "Nur lokale Hostnamen sind erlaubt")
                return False
            origin = self.headers.get("Origin")
            if origin and origin != f"http://{host}":
                self.send_error(403, "Cross-Origin-Anfragen sind nicht erlaubt")
                return False
            return True

        def _send_json(self, status: int, value: dict) -> None:
            payload = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(payload)

        def do_GET(self) -> None:
            if not self._local_request():
                return
            if self.path not in {"/", "/index.html", "/display.js"}:
                self.send_error(404)
                return
            try:
                javascript = self.path == "/display.js"
                payload = (SIMULATOR_DIR / ("display.js" if javascript else "index.html")).read_bytes()
            except OSError:
                self.send_error(500, "Simulator-Seite konnte nicht gelesen werden")
                return
            self.send_response(200)
            content_type = "text/javascript" if javascript else "text/html"
            self.send_header("Content-Type", f"{content_type}; charset=utf-8")
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(payload)

        def do_POST(self) -> None:
            if not self._local_request():
                return
            if self.path != "/action":
                self.send_error(404)
                return
            if self.headers.get_content_type() != "application/json":
                self.send_error(415, "Content-Type muss application/json sein")
                return
            try:
                length = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                self.send_error(400, "Ungültige Content-Length")
                return
            if not 0 < length <= MAX_BODY:
                self.send_error(413 if length > MAX_BODY else 400, "Ungültige Anfragegröße")
                return
            try:
                command = json.loads(self.rfile.read(length))
            except (json.JSONDecodeError, UnicodeDecodeError):
                self.send_error(400, "Ungültiges JSON")
                return
            action = command.get("action") if isinstance(command, dict) else None
            if not isinstance(action, str) or action not in ALLOWED_ACTIONS:
                self.send_error(400, "Unbekannte Aktion")
                return
            if action in ALLOWED_VALUES:
                value = command.get("value")
                if not isinstance(value, str) or value not in ALLOWED_VALUES[action]:
                    self.send_error(400, "Ungültiger Szenariowert")
                    return
            if action == "updatefailure" and type(command.get("value")) is not bool:
                self.send_error(400, "Update-Fehlersimulation muss boolesch sein")
                return
            if action in {"tap", "swipe"}:
                coordinates = ("x", "y") if action == "tap" else ("x", "y", "end_x", "end_y")
                for key, limit in zip(coordinates, (480, 320, 480, 320)):
                    value = command.get(key)
                    if type(value) is not int or not 0 <= value < limit:
                        self.send_error(400, "Ungültige Touch-Koordinaten")
                        return
            try:
                self._send_json(200, bridge.command(command))
            except (BrokenPipeError, OSError, RuntimeError) as error:
                self._send_json(503, {"error": str(error)})

    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    print(f"Spool Scanner · Simulator: http://127.0.0.1:{args.port}/", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nSimulator-Server wird beendet", file=sys.stderr)
    finally:
        server.server_close()
        bridge.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
