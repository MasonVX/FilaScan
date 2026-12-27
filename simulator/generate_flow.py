"""Replay named touchscreen paths and package the native Slint frames as one HTML file."""
import base64
import json
from pathlib import Path
import struct
import subprocess
import sys

from flow import nfc, spool
from serve import SIMULATOR_DIR, SimulatorBridge, cache_product_images


def updates(add):
    def tap(x, y):
        return {"action": "tap", "x": x, "y": y}

    swipe = dict(action="swipe", x=240, y=315, end_x=240, end_y=145)
    add("status", "Kontrollzentrum · Online", "home", "Vom unteren Rand hochwischen",
        [swipe], "status")
    add("features", "Funktionen · Online", "status", "Funktionen öffnen",
        [tap(200, 140)], "features")
    for mode, title in [
        ("offline", "Offline · Änderung ausstehend"),
        ("basic", "Basismodus"),
        ("legacy", "Älteres Plugin"),
        ("denied", "Zugriff verweigert"),
        ("nowifi", "Kein WLAN"),
        ("checking", "Verbindung wird geprüft"),
    ]:
        commands = [dict(action="mode", value=mode)]
        if mode == "offline":
            commands = [dict(action="tag", value="bambu"), dict(action="tag", value="none"),
                        *commands, dict(action="tag", value="location")]
        key = f"status-{mode}"
        add(key, f"Kontrollzentrum · {title}", "home", f"{title} · hochwischen",
            [*commands, swipe], "status")
        if mode in {"offline", "basic"}:
            add(f"features-{mode}", f"Funktionen · {title}", key, "Funktionen öffnen",
                [tap(200, 140)], "features")
    add("update", "Stabiler Kanal", "status", "Firmware-Update", [tap(424, 265)], "update")
    add("beta", "Beta verfügbar", "update", "Beta auswählen", [tap(389, 119)], "beta")
    add("update-confirm", "Installation bestätigen", "beta", "Installieren",
        [tap(100, 280)], "update-confirm")
    add("installing", "Installation läuft", "update-confirm", "Installation starten",
        [tap(345, 280), dict(action="updateat", seconds=5)], "installing")
    add("countdown", "Neustart", "installing", "Installation beendet",
        [dict(action="updateat", seconds=9)], "countdown")


def capture(binary):
    nodes, paths = {}, {}
    group = "Start"

    def add(key, title, parent, label, commands, expected):
        if key in nodes:
            raise ValueError(f"Doppelte ID: {key}")
        paths[key] = (paths[parent] if parent else []) + commands
        # A fresh process isolates writes, archives and private Slint overlay state.
        sim = SimulatorBridge(binary)
        try:
            for command in paths[key]:
                state = sim.command(command)
                if "error" in state:
                    raise RuntimeError(f"{key}: {command}: {state['error']}")
        finally:
            sim.close()
        if key in {"bambu", "prusa"} and not state["image_loaded"]:
            raise RuntimeError(f"{key}: Produktbild fehlt. Bitte Bilder in simulator/.images prüfen.")
        if state["screen"] != expected:
            raise RuntimeError(f"{key}: {expected} erwartet, {state['screen']} erreicht: {state['message']}")
        frame = state["frame"]
        png = base64.b64decode(frame, validate=True)
        if png[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", png[16:24]) != (480, 320):
            raise ValueError(f"{key}: ungültiger Screenshot")
        if parent and nodes[parent]["frame"] == frame:
            raise ValueError(f"{parent} → {key}: Bild unverändert")
        section = group
        if key.startswith("wizard-"):
            section = "Neue Spule"
        elif key.startswith("clear-"):
            section = "Sticker leeren"
        elif key.startswith("write-"):
            section = "NFC schreiben"
        nodes[key] = dict(id=key, title=title, parent=parent, label=label, group=section, frame=frame)

    add("home", "Startbildschirm", None, "", [{"action": "reset"}], "home")
    group = "Spulen"
    spool.routes(add)
    group = "NFC schreiben"
    nfc.routes(add)
    group = "Gerät & Updates"
    updates(add)
    group = "Etikettendrucker"
    def tap(x, y):
        return dict(action="tap", x=x, y=y)
    add("printer", "Etikettendrucker", "status", "Etikettendrucker öffnen", [tap(100,202)], "printer")
    add("printer-auto", "Automatik aktiv", "printer", "Bei Neuanlage einschalten", [tap(330,280)], "printer")
    add("print-label", "Etikett bestätigen", "menu", "Etikett drucken", [tap(350,69)], "print-label")
    add("print-template", "Einmalige Vorlage", "print-label", "Compact wählen", [tap(160,194)], "print-label")
    add("print-result", "Versand ohne Bestätigung", "print-template", "Drucken", [tap(250,282)], "print-result")
    add("print-unknown", "Unklarer Druckausgang", "print-label", "Antwortverlust simulieren",
        [dict(action="printer",value="timeout"),tap(250,282)], "print-result")
    return list(nodes.values())


def main():
    cache_product_images()
    nodes = capture(Path(sys.argv[1]).resolve())
    root = SIMULATOR_DIR.parent
    revision = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], cwd=root, text=True).strip()
    template = (SIMULATOR_DIR / "flow" / "viewer.html").read_text(encoding="utf-8")
    page = template.replace("__REVISION__", revision).replace(
        "__SCREENS__", json.dumps(nodes, ensure_ascii=False).replace("<", "\\u003c"))
    output = root / "dist" / "ui-flow.html"
    output.parent.mkdir(exist_ok=True)
    tmp = output.with_suffix(".tmp")
    tmp.write_text(page, encoding="utf-8")
    tmp.replace(output)
    print(f"{len(nodes)} Ansichten · {len(nodes)-1} Schritte · {output}")


if __name__ == "__main__":
    main()
