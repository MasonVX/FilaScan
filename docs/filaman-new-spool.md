# Neue Spulen und Schreibaufträge aus FilaMan

## 1. Webintegration zuerst

- FilaMan startet über die vorhandene Spulenaktion einen Auftrag für ein aktives Gerät. Spool Scanner meldet seine IP bereits per Heartbeat und empfängt POST /api/v1/rfid/write auf Port 80.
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

## Lokaler Prüfstand

Der Webstart setzt ein für FilaScan Import 0.4.0 freigegebenes Gerät voraus.
Der FilaMan-Server muss die beim Heartbeat gemeldete Geräte-IP im lokalen
Netz per HTTP auf Port 80 erreichen. In der Spulenverwaltung die RFID-Aktion
für eine Spule mit freiem Platz starten und Spool Scanner auswählen. Erst nach
Anzeige der Zielspule am Gerät den Sticker auflegen und bestätigen.
Abbrechen im Browser beendet im geprüften FilaMan-Frontend nur die
Statusabfrage. Am Gerät schließen oder die 60 Sekunden abwarten.

Das Plugin prüft den Geräteauftrag über dessen ursprünglichen Zeitstempel
und akzeptiert ihn maximal 90 Sekunden lang. Vor dem Schreibzugriff und vor
der Rückmeldung muss derselbe Auftrag noch offen sein. FilaMan führt nur
einen aktuellen Auftrag pro Gerät. Bei einer abgelehnten Anforderung, etwa
zum Ersetzen eines belegten RFID-Platzes, kann die Weboberfläche bis zum
Ablauf ihrer eigenen Wartezeit weiter auf eine Rückmeldung warten.

Die Backendtests verwenden eine isolierte Datenbank, die echte FilaMan-API
und einen simulierten HTTP-Empfänger. Die Simulatoransichten sind freigegeben und der Assistent ist in der
Gerätefirmware angebunden. Der Test am physischen Leser steht noch aus.

## Ablauf auf dem Gerät

1. **Neue Spule anlegen** öffnen. Dafür muss das Gerät online und in
   FilaScan Import 0.4.0 für die Neuanlage und NFC-Zuordnung freigegeben sein.
2. Hersteller, Material und Filament aus FilaMan wählen. Die Füllmenge
   stammt aus dem Filamentprofil, ersatzweise sind 1000 g voreingestellt.
   Den ersten verfügbaren Lagerort prüfen und bei Bedarf per Liste oder
   zugeordnetem Lagerort-Tag ändern.
3. **Weiter** öffnet die Stickeransicht. Bis hierhin wird nichts angelegt.
   Einen leeren, beschreibbaren NTAG213, 215 oder 216 auflegen.
4. **Spule anlegen und Sticker schreiben** bestätigen. Das Plugin prüft die
   UID und erzeugt eine Spule. Der Leser schreibt die zurückgegebene ID,
   liest den Sticker zur Kontrolle erneut und ordnet die UID in FilaMan zu.
5. **Fertig** zeigt die Spule an.

Bei einer unklaren Antwort oder einem Schreibabbruch im Dialog bleiben und
denselben Sticker erneut auflegen. Der offene Vorgang verwendet dieselbe
Anfrage-ID beziehungsweise die erhaltene Spulen-ID. Die Wiederaufnahme gilt
innerhalb des laufenden Dialogs. Nach Abbruch oder Neustart zuerst den
Bestand in FilaMan prüfen. Eine bereits angelegte Spule bleibt bestehen.
