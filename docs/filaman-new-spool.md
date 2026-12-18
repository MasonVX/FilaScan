# Neue Spulen und Schreibaufträge aus FilaMan

## 1. Webintegration zuerst

- FilaMan startet über die vorhandene Spulenaktion einen Auftrag für ein aktives Gerät. FilaScan meldet seine IP bereits per Heartbeat und empfängt POST /api/v1/rfid/write auf Port 80.
- Nur positive Spulen-IDs akzeptieren. Keine Lagerort-Tags, kein Ersetzen, keine parallelen Aufträge. Erweiterte Felder ändern das kompakte NDEF-Format nicht.
- Der Aufruf enthält keine Signatur. Der HTTP-Handler kennt die Quell-IP nicht. Daher über FilaScan Import 0.4.0 den offenen Auftrag des registrierten Geräts mit Ziel und Zeitfenster prüfen. Spulendaten aus FilaMan laden und lokal bestätigen lassen. Die lokale Schreibfunktion bleibt ab Plugin 0.3.0 verfügbar.
- UID und freie Slots prüfen, schreiben, dieselbe UID zurücklesen, konfliktgeschützt binden. Ergebnis über /devices/rfid-result melden. Nach erfolgreicher Bindung nur UID melden, da eine erneute native Zuweisung mit spool_id fremde Chips ersetzen kann. Abbruch, Timeout und Verbindungsfehler gesondert testen.

## 2. Neue Spule aus dem Katalog

- Gerätetoken im isolierten Backend prüfen. Der native POST /spools verlangt spools:create. Die Standardregistrierung vergibt dieses Recht nicht. FilaScan Import 0.4.0 bietet deshalb autorisierten Geräten POST /devices/filascan/spools mit filament_id, location_id, filament_weight_g und request_id (UUID). Die Antwort liefert spool_id. Dieselbe Anfrage darf bei Wiederholung keine zweite Spule erzeugen.
- Nur vorhandene Filamente der eigenen Instanz anbieten, auch ohne Bestand. Native Hersteller, Filamente und Lagerorte seitenweise laden. Nur belegte Hersteller- und Materialfilter zeigen. Produktbilder erst nach Auswahl laden.
- Neu, Füllmenge netto als Restmenge, Gesamtgewicht inklusive Leerspule. Keine Waage, kein externer Katalog und keine Offline-Neuanlage.

## 3. Simulator und Freigabe

- Einstieg bei leerem Sticker und vom Startbildschirm. Bestehende Spule oder neue Spule wählen. Vier Schritte für Hersteller, Material, Filament mit Farbfläche und Prüfung von Lagerort und Füllmenge. Lagerort auch per Tag. Zurück und Abbrechen erhalten die Daten bis zum Verlassen.
- Deutsch und Englisch auf 480 × 320 prüfen. Vor der Firmwareintegration des Assistenten die Ansichten zur Freigabe zeigen.
- Nach Freigabe die Auswahl an die API anbinden. Vor dem Anlegen Sticker prüfen. Bei unklarer Antwort dieselbe Vorgangs-ID wiederverwenden. Bei Schreibabbruch mit derselben Spulen-ID fortfahren. Danach die normale Spulenansicht öffnen.
- Abnahme mit leerem und belegtem Sticker, UID-Wechsel, vollen Slots, Zeitüberschreitung, fehlenden Rechten, Offlinebetrieb und alter Plugin-Version. Hardwaretest und Veröffentlichung erst nach Freigabe.
