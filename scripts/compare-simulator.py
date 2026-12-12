#!/usr/bin/env python3
"""Compare already running local FilaScan simulators without changing them on load."""

from __future__ import annotations

import argparse
import base64
from http.client import HTTPConnection, HTTPException
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path


PAGE = Path(__file__).resolve().parents[1] / "simulator" / "compare.html"
INSTANCES = {
    "reference": 8787,
    "home": 8781,
    "status": 8782,
    "spool": 8783,
    "location": 8784,
    "nfc": 8785,
    "import": 8786,
    "settings": 8788,
}
REFERENCE_MODES = {"online", "legacy", "offline"}
VALUES = {
    "mode": REFERENCE_MODES | {"basic", "checking", "nowifi", "denied"},
    "tag": {"none", "bambu", "prusament", "ntag", "locked"},
    "language": {"de", "en"},
}
MAX_COMMAND = 1024
MAX_SNAPSHOT = 768 * 1024
PNG_HEADER = bytes.fromhex("89504e470d0a1a0a0000000d49484452000001e000000140")


def validate_command(body: object) -> dict:
    if not isinstance(body, dict) or not isinstance(action := body.get("action"), str):
        raise ValueError("Ungültige Aktion")
    if action in VALUES:
        value = body.get("value")
        if isinstance(value, str) and value in VALUES[action]:
            return {"action": action, "value": value}
        raise ValueError("Ungültiger Szenariowert")
    if action in {"tap", "swipe"}:
        coordinates = ("x", "y") if action == "tap" else ("x", "y", "end_x", "end_y")
        command = {"action": action}
        for key, limit in zip(coordinates, (480, 320, 480, 320)):
            value = body.get(key)
            if type(value) is not int or not 0 <= value < limit:
                raise ValueError("Touch-Koordinaten müssen innerhalb von 480 × 320 liegen")
            command[key] = value
        return command
    if action in {"snapshot", "reset"}:
        return {"action": action}
    raise ValueError("Unbekannte Aktion")


def reference_supports(command: dict) -> bool:
    action = command["action"]
    return action != "language" and (action != "mode" or command["value"] in REFERENCE_MODES)


def simulator_action(port: int, command: dict) -> dict:
    connection = HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        connection.request("POST", "/action", json.dumps(command), {"Content-Type": "application/json"})
        response = connection.getresponse()
        if response.status != 200:
            raise ValueError(f"Simulator antwortet mit HTTP {response.status}")
        payload = response.read(MAX_SNAPSHOT + 1)
    finally:
        connection.close()
    if len(payload) > MAX_SNAPSHOT:
        raise ValueError("Simulator-Antwort ist zu groß")
    state = json.loads(payload)
    if not isinstance(state, dict):
        raise ValueError("Ungültiger Simulator-Zustand")
    if isinstance(state.get("error"), str):
        raise ValueError(state["error"])
    frame = state.get("frame")
    if not isinstance(frame, str) or not base64.b64decode(frame, validate=True).startswith(PNG_HEADER):
        raise ValueError("Kein gültiges PNG-Display mit 480 × 320 Pixeln")
    return state


class ComparisonHandler(BaseHTTPRequestHandler):
    server_version = "FilaScanComparison/1.0"

    def local_request(self) -> bool:
        port = self.server.server_port
        host = self.headers.get("Host", "")
        origin = self.headers.get("Origin")
        site = self.headers.get("Sec-Fetch-Site")
        if (
            host not in {f"127.0.0.1:{port}", f"localhost:{port}"}
            or (origin is not None and origin != f"http://{host}")
            or site not in {None, "same-origin", "none"}
        ):
            self.send_error(403, "Nur Anfragen vom lokalen Vergleich sind erlaubt")
            return False
        return True

    def send_payload(self, status: int, content_type: str, payload: bytes) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'unsafe-inline'; "
            "connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'",
        )
        self.end_headers()
        self.wfile.write(payload)

    def send_json(self, status: int, value: dict) -> None:
        payload = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        self.send_payload(status, "application/json; charset=utf-8", payload)

    def do_GET(self) -> None:
        if not self.local_request():
            return
        if self.path not in {"/", "/compare.html", "/display.js"}:
            self.send_error(404)
            return
        try:
            javascript = self.path == "/display.js"
            page = (PAGE.with_name("display.js") if javascript else PAGE).read_bytes()
        except OSError:
            self.send_error(500, "Vergleichsseite konnte nicht gelesen werden")
            return
        content_type = "text/javascript" if javascript else "text/html"
        self.send_payload(200, f"{content_type}; charset=utf-8", page)

    def do_POST(self) -> None:
        if not self.local_request():
            return
        instance = self.path.removeprefix("/api/")
        if instance == self.path or instance not in INSTANCES:
            self.send_json(404, {"error": "Unbekannter Simulator"})
            return
        if self.headers.get_content_type() != "application/json":
            self.send_json(415, {"error": "Content-Type muss application/json sein"})
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            length = 0
        if not 0 < length <= MAX_COMMAND:
            self.send_json(413 if length > MAX_COMMAND else 400, {"error": "Ungültige Anfragegröße"})
            return
        try:
            body = json.loads(self.rfile.read(length))
        except (ValueError, RecursionError):
            self.send_json(400, {"error": "Ungültiges JSON"})
            return
        try:
            command = validate_command(body)
        except ValueError as error:
            self.send_json(400, {"error": str(error)})
            return
        if instance == "reference" and not reference_supports(command):
            self.send_json(422, {"error": "In der Referenz nicht verfügbar"})
            return
        try:
            state = simulator_action(INSTANCES[instance], command)
        except (OSError, HTTPException):
            self.send_json(503, {"error": "Simulator nicht erreichbar"})
            return
        except (ValueError, RecursionError) as error:
            self.send_json(502, {"error": str(error)})
            return
        self.send_json(200, state)

    def log_request(self, code: int | str = "-", size: int | str = "-") -> None:
        if isinstance(code, int) and code >= 500 and code != 503:
            super().log_request(code, size)


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Bereits laufende lokale FilaScan-Simulatoren vergleichen.",
        epilog="Die Simulatoren separat starten. Beim Öffnen werden nur ihre Displayzustände gelesen.",
    )
    parser.add_argument("--port", type=int, default=8790, help="Lokaler HTTP-Port (Standard: 8790)")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535 or args.port in INSTANCES.values():
        parser.error("Einen freien Port außerhalb der Simulator-Ports wählen")
    try:
        with ThreadingHTTPServer(("127.0.0.1", args.port), ComparisonHandler) as server:
            print(f"FilaScan-Vergleich: http://127.0.0.1:{args.port}/", flush=True)
            server.serve_forever()
    except KeyboardInterrupt:
        pass
    except OSError as error:
        parser.exit(1, f"Vergleichsserver konnte nicht starten: {error}\n")


if __name__ == "__main__":
    main()
