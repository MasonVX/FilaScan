"""German spool and sticker-management routes for the simulator tour."""


def routes(add):
    def tap(x, y):
        return {"action": "tap", "x": x, "y": y}

    def tag(value):
        return {"action": "tag", "value": value}

    add("review", "Filament abgleichen", "home", "Mehrere mögliche Treffer",
        [dict(action="review", empty=False)], "review")
    add("review-confirm", "Auswahl bestätigen", "review", "Lemon Yellow wählen",
        [tap(140,113)], "review-confirm")
    add("review-empty", "Kein Treffer", "home", "Unbekanntes Filament",
        [dict(action="review", empty=True)], "review")
    add("review-new", "Neuanlage bestätigen", "review-empty", "Neu anlegen",
        [tap(398,280)], "review-confirm")
    add("location-detail", "Lagerort anzeigen", "home", "Lagerort-Sticker scannen",
        [tag("location")], "location-detail")
    add("location-menu", "Lagerort verwalten", "location-detail", "Aktionsmenü öffnen",
        [tap(440, 262)], "location-detail")
    add("location-clear", "Lagerort-Sticker leeren", "location-menu", "Sticker leeren",
        [tap(210, 263)], "clear-ready")
    add("location-released", "Lagerort-Sticker freigegeben", "location-clear", "Leeren bestätigen",
        [tap(300, 283)], "clear-result")
    add("bambu", "Bambu-Spule scannen", "home", "Bambu-Tag auflegen",
        [tag("bambu")], "spool")
    add("scan-location", "Spule umgelagert", "bambu", "Lagerort-Sticker scannen",
        [tag("none"), tag("location")], "spool")
    add("prusa", "Prusament-Spule scannen", "home", "Prusament-Tag auflegen",
        [tag("prusament")], "spool")
    add("photo", "Produktbild vergrößern", "bambu", "Produktbild antippen",
        [tap(110, 110)], "spool")
    add("color", "Farbe anzeigen", "bambu", "Farbe antippen",
        [tap(340, 95)], "spool")
    add("menu", "Weitere Aktionen", "bambu", "Aktionsmenü öffnen",
        [tap(440, 262)], "spool")
    add("details", "Spulendetails", "menu", "Spulendetails öffnen",
        [tap(355, 116)], "spool")
    add("write-wait", "NFC-Sticker schreiben", "menu", "Sticker hinzufügen",
        [tap(355, 208)], "nfc-wait")
    add("location", "Lagerort auswählen", "bambu", "Lagerort antippen",
        [tap(140, 262)], "location")
    add("moved", "Lagerort geändert", "location", "Regal C1 auswählen",
        [tap(120, 110)], "spool")
    add("archive-confirm", "Archivierung bestätigen", "location", "Spule archivieren",
        [tap(120, 285)], "archive-confirm")
    add("archived", "Spule archiviert", "archive-confirm", "Archivieren bestätigen",
        [tap(350, 285)], "archived")
    add("write-ready", "Leeren Sticker erkennen", "write-wait", "Leeren Sticker auflegen",
        [tag("ntag")], "nfc-ready")
    add("write-result", "Sticker zuordnen", "write-ready", "Schreiben bestätigen",
        [tap(300, 283)], "nfc-success")
    add("clear-scan", "Zugeordneten Sticker öffnen", "write-result", "Fertig antippen",
        [tap(350, 285)], "spool")
    add("clear-menu", "Aktionen für den Sticker", "clear-scan", "Aktionsmenü öffnen",
        [tap(440, 262)], "spool")
    add("clear-wait", "Sticker erneut auflegen", "clear-menu", "Sticker entfernen und Leeren wählen",
        [tag("none"), tap(350, 162)], "clear-wait")
    add("clear-ready", "Sticker zum Leeren erkannt", "clear-wait", "Zugeordneten Sticker auflegen",
        [tag("ntag")], "clear-ready")
    add("clear-result", "Sticker geleert", "clear-ready", "Sticker jetzt leeren",
        [tap(300, 283)], "clear-result")
