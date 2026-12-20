"""German NFC writing and new-spool wizard routes."""


def routes(add):
    def tap(x, y):
        return {"action": "tap", "x": x, "y": y}

    ntag = {"action": "tag", "value": "ntag"}

    add("nfc-kind", "Stickerart auswählen", "home",
        "NFC-Sticker schreiben", [tap(200, 237)], "nfc-kind")
    add("nfc-picker", "Vorhandene Spule auswählen", "nfc-kind",
        "Spulen-Sticker auswählen", [tap(240, 105)], "nfc-picker")
    add("nfc-wait", "Sticker für vorhandene Spule", "nfc-picker",
        "Bambu Lab PLA Basic auswählen", [tap(200, 110)], "nfc-wait")
    add("nfc-ready", "Leeren Sticker bestätigen", "nfc-wait",
        "Leeren NTAG auflegen", [ntag], "nfc-ready")
    add("nfc-success", "Sticker zugeordnet", "nfc-ready",
        "Schreiben bestätigen", [tap(240, 235)], "nfc-success")

    add("location-tag-picker", "Lagerort auswählen", "nfc-kind",
        "Lagerort-Sticker auswählen", [tap(240, 175)], "nfc-picker")
    add("location-tag-wait", "Sticker für Lagerort", "location-tag-picker",
        "Trockenbox 2 auswählen", [tap(200, 190)], "nfc-wait")
    add("location-tag-ready", "Leeren Sticker für Lagerort bestätigen", "location-tag-wait",
        "Leeren NTAG auflegen", [ntag], "nfc-ready")
    add("location-tag-result", "Lagerort-Sticker geschrieben", "location-tag-ready",
        "Schreiben bestätigen", [tap(240, 235)], "nfc-success")

    add("web-write", "Schreibauftrag aus FilaMan", "home",
        "In FilaMan starten", [{"action": "webwrite"}], "nfc-wait")

    add("wizard-maker", "Hersteller auswählen", "home",
        "Neue Spule anlegen", [tap(200, 287)], "wizard-maker")
    add("wizard-material", "Material auswählen", "wizard-maker",
        "Prusament auswählen", [tap(100, 92)], "wizard-material")
    add("wizard-filament", "Filament auswählen", "wizard-material",
        "PLA auswählen", [tap(100, 92)], "wizard-filament")
    add("wizard-details", "Spulendaten", "wizard-filament",
        "Galaxy Black auswählen", [tap(100, 92)], "wizard-details")
    add("wizard-location", "Lagerort auswählen", "wizard-details",
        "Lagerort öffnen", [tap(270, 187)], "wizard-location")
    add("wizard-location-tag", "Lagerort-Tag lesen", "wizard-location",
        "Lagerort-Tag lesen", [tap(100, 235)], "wizard-location-tag")
    add("wizard-tag-location", "Lagerort vom Tag", "wizard-location-tag",
        "Test-Tag für Trockenbox 1 auswählen", [tap(100, 140)], "wizard-details")
    add("wizard-manual-location", "Lagerort aus Liste", "wizard-location",
        "Trockenbox 1 auswählen", [tap(100, 190)], "wizard-details")
    add("wizard-wait", "Sticker für neue Spule", "wizard-details",
        "Weiter", [tap(380, 285)], "wizard-wait")
    add("wizard-ready", "Schreiben bestätigen", "wizard-wait",
        "Leeren NTAG auflegen", [ntag], "wizard-ready")
    add("wizard-success", "Neue Spule mit Sticker", "wizard-ready",
        "Spule anlegen und Sticker schreiben", [tap(240, 235)], "nfc-success")
