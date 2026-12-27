# Spool Scanner · Simulator

## Etikettendrucker

Vom unteren Rand hochwischen und **Etikettendrucker** öffnen. Eine Vorlage
wählen und bei Bedarf **Bei Neuanlage** einschalten. Eine vorhandene Spule
kann über **••• → Etikett drucken** mit einer einmaligen Vorlage gedruckt werden.
Der Simulator nutzt ausschließlich Testdaten. Es gibt keine Verbindung zu
einem Drucker. Zurücksetzen deaktiviert die Automatik wieder.

In der Entwickleransicht (`?mode=dev`) simuliert das Feld **Etikettendrucker**
unter anderem eine fehlende Freigabe, eine entfernte Vorlage, einen belegten
Drucker oder eine verlorene Antwort. Die Druckmeldung lässt sich durch
Antippen ausblenden. Bei der Online-Neuanlage über den Assistenten oder
beim bestätigten Import lässt sich die Automatik testen.

## Interaktives UI-Flowchart

Im Projektverzeichnis mit Python 3 und der stabilen Rust-Toolchain ausführen.

```sh
./scripts/generate-ui-flow.sh
```

Danach `dist/ui-flow.html` lokal im Browser öffnen. Die HTML-Datei enthält
alle 480 × 320 großen PNGs und benötigt weder Server noch Internet. Für die
erste Generierung müssen die beiden Produktbilder in `simulator/.images/`
vorliegen oder vom Simulator heruntergeladen werden können.

**Alle** zeigt den gesamten Baum. Die übrigen Register zeigen einzelne
Abläufe mit ihren Voraussetzungen. Ziehen verschiebt die Karte, das Mausrad
zoomt. Mit der Miniaturkarte oder **Ansicht finden** zu einem Knoten springen.
Ein Klick öffnet den Screenshot in Originalgröße mit den angrenzenden
Schritten. **Vollbild** vergrößert ihn, Escape schließt die Vorschau.

Die Karte zeigt reguläre Beispielpfade der deutschen Online-Simulation.
Gleiche Ansichten können in mehreren Pfaden vorkommen. Zurück, Abbrechen und
der globale Statusaufruf werden nicht an jedem Knoten wiederholt. Die Pfeile
in der Vorschau navigieren im Diagramm, nicht auf einem echten Gerät.

### Neue Ansichten ergänzen

Die Pfade stehen in `simulator/flow/spool.py`, `simulator/flow/nfc.py` und
für Geräteupdates in `simulator/generate_flow.py`. Ein neuer Schritt erhält
ID, Titel, Ausgangsknoten, Aktionsbeschriftung, Simulatorbefehle und erwartete
Ansicht. Eltern müssen vor den Kindern definiert sein. Beispiel aus der Spulenansicht:

```python
add("location", "Lagerort auswählen", "bambu", "Lagerort antippen",
    [tap(140, 262)], "location")
```

Der Generator spielt jeden Pfad in einem eigenen Simulatorprozess ab.
Bei falscher Ansicht, fehlenden Produktbildern oder unverändertem Bild zum
Vorgänger bleibt die letzte erfolgreiche HTML-Datei erhalten. Private Overlays
der Spulenansicht melden alle `spool`. Dort erkennt der Bildvergleich einen
wirkungslosen Tipp, aber nicht jedes falsch geöffnete Menü. Neue Pfade werden
bewusst ergänzt, die Bilder und Verbindungen entstehen bei jedem Lauf neu.

## Im Browser ausprobieren

[Öffentliche stabile Demo starten](https://masonvx.github.io/spool-scanner-firmware/demo/)

Die Demo bietet den Wechsel zur Beta an, wenn eine neuere Beta verfügbar ist.
Ohne neuere Beta führt die Beta-Adresse zur stabilen Demo zurück.

Die WebAssembly-Version rendert die Slint-Oberfläche des Geräts in einem
480 × 320 Pixel großen Canvas. NFC, FilaMan und Updates sind simuliert.
Jeder Tab hat einen eigenen Bestand und Sticker. Neuladen setzt beides zurück.

Tippe oberhalb des Lesers auf Bambu Lab, Prusament oder den NFC-Sticker.
Ein weiterer Tipp auf das Objekt oder den Sensor nimmt es vom Leser.
Die zuletzt gescannte Spule bleibt sichtbar, bis du oben rechts auf **×** tippst
oder einen neuen Scan startest. Zum Schreiben auf dem
Display **Write NFC sticker → Spool sticker** wählen, die Spule auswählen, den Sticker
auflegen und bestätigen. Nach dem Schließen des Dialogs den Sticker
entfernen und erneut auflegen, um die Zuordnung zu prüfen.

Auf dem Startbildschirm zeigt der Lagerort-Sticker die Trockenbox und ihren
Bestand. Über **••• → Clear sticker** lässt sich der Sticker nach Bestätigung
leeren. **Reset** stellt den Demo-Zustand wieder her.

Zum Umlagern eine Spule scannen, die Spulenansicht abwarten und dann
den Lagerort-Sticker für „Trockenbox 1“ auflegen. Für einen weiteren
Wechsel die Spule erneut scannen. Einen eigenen Lagerort-Sticker kannst
du auf dem Startbildschirm über **Write NFC sticker → Location sticker**
mit dem leeren NFC-Sticker erstellen.

Einmalig mit Rustup und einer aktuellen stabilen Rust-Toolchain installieren:

```sh
rustup target add wasm32-unknown-unknown --toolchain stable
cargo +stable install wasm-bindgen-cli --version 0.2.126 --locked
```

Danach genügt ein Befehl im Projektverzeichnis:

```sh
./scripts/run-simulator.sh --wasm
```

- [Demo](http://127.0.0.1:8789/) mit Bambu, Prusament, Sticker, FilaMan-Modus und Sprache.
- [Entwicklermodus](http://127.0.0.1:8789/?mode=dev) mit weiteren Verbindungszuständen, Schreibfehlern und OTA-Abbruch.

Python 3 liefert nur statische Dateien aus. Nach Änderungen den Befehl erneut
ausführen und die Seite neu laden. Mit `--wasm --port 8800` lässt sich der
Port ändern. Die optionalen Produktbilder werden beim ersten Build wie beim
nativen Simulator zwischengespeichert.

### Test und Bereitstellung

Mit laufendem Server, Chrome und uv:

```sh
uv run --with playwright python scripts/test-simulator-wasm.py http://127.0.0.1:8789/
```

`./scripts/build-simulator-wasm.sh` erzeugt die statischen Dateien unter
`dist/demo/beta/`. Die Kopfzeile zeigt die Firmwareversion aus
`core/Cargo.toml`. Mit `./scripts/package-demo.sh` lässt sich das getestete
Verzeichnis lokal als `dist/FilaScan-<Version>-demo.tar.gz` verpacken.

### Veröffentlichung mit Firmware-Releases

Für jeden stabilen Release und jede Beta baut GitHub Actions den Simulator und die Gerätefirmware
parallel aus demselben Commit. Der Simulator-Workflow prüft die Tag-Formate,
die Slint-Oberfläche und beide Browsermodi in Chrome. Erst wenn beide Builds
und die Tests bestanden sind, wird das Demo-Archiv an den jeweiligen Release angehängt.

GitHub Pages stellt die stabile Demo unter `/demo/` bereit. Eine neuere Beta
ist über den Kanalumschalter unter `/demo/beta/` erreichbar. Die Website nutzt
die archivierten Demo-Pakete der jeweiligen Firmware-Releases. Fehlt ein
benötigtes Paket oder stimmt seine Version nicht, stoppt die Veröffentlichung
vor dem Deployment. Die bisherige Website bleibt dann online.

Der Simulator verwendet Beispieldaten im Arbeitsspeicher. Reichweite, RF-Timing
und echte PN5180-/PN532-Kommunikation werden auf dem Gerät geprüft. Die
Webkonfiguration und die FilaMan-API des Geräts sind unabhängig vom Simulator.

## Nativen Simulator starten

Voraussetzungen sind eine stabile Rust-Toolchain ab 1.90 und Python 3.

```sh
./scripts/run-simulator.sh
```

Die aktuelle Oberfläche läuft auf [127.0.0.1:8788](http://127.0.0.1:8788/).
Mit `--port PORT` lässt sich ein anderer lokaler Port wählen. Der Simulator
endet mit Strg+C im Terminal.

1. Im angezeigten Touchscreen **NFC-Sticker schreiben → Spulen-Sticker** antippen und die
   gewünschte Spule wählen. Alternativ unter **Tag am Lesegerät** Bambu Lab PLA
   Basic Schwarz (RFID, FilaMan #42) oder Prusament PLA Galaxy Black
   (OpenPrintTag, FilaMan #73) auflegen und den Schreibdialog über **••• → Sticker hinzufügen**
   öffnen. Ein Tipp auf das Bild, den Farbcode oder das Farbfeld öffnet die
   Vollbildansicht. Ein weiterer Tipp führt zur Spule zurück.
   **••• → Spulendetails** zeigt unter anderem die externe ID und die
   Tag-UID. Zum Scrollen innerhalb der Tabelle mit der Maus ziehen. Die Spulendaten verwenden dieselbe
   Anzeigeformatierung wie die Firmware. Das Prusament-Beispiel wird aus einem OpenPrintTag-Beispieldatensatz
   dekodiert. Bambu verwendet vorbereitete Daten einer Beispielspule.
2. Unter **Tag am Lesegerät** den **NTAG-Sticker** auflegen und auf dem
   Display bestätigen. Der Status neben dem Display unterscheidet zwischen
   geschriebenem NDEF und erfolgreicher Zuordnung.
3. Für eine Unterbrechung oder falsches Rücklesen vor der Bestätigung unter
   **Nächster Schreibfehler** einen Fehler wählen. Nach einem Schreibabbruch
   denselben NTAG erneut auflegen. **Simulation zurücksetzen** stellt den
   leeren Sticker wieder her.

## Referenz und aktuelle Version vergleichen

Alle Ansichten werden gemeinsam auf `feature/ui-review` entwickelt. Für einen
Vergleich starte die folgenden Befehle im selben Checkout in jeweils einem
eigenen Terminal. Bereits laufende Dienste kannst du weiterverwenden.

| Oberfläche | Befehl |
| --- | --- |
| [Aktuelle Version · 8788](http://127.0.0.1:8788/) | `./scripts/run-simulator.sh` |
| [Referenz · 8787](http://127.0.0.1:8787/) | `./scripts/run-simulator.sh --reference` |
| [Vergleich · 8790](http://127.0.0.1:8790/) | `python3 scripts/compare-simulator.py` |

Die Referenz nutzt den Stand vor der Überarbeitung (`4ab4499`). Das Skript
entpackt die benötigten Dateien aus der lokalen Git-Historie nach
`simulator/target/reference` und baut die Referenz separat. Der aktuelle
Branch bleibt dabei ausgecheckt.

Der Vergleich zeigt beim Öffnen die beiden aktuellen Displayzustände.
Mit Tippen und Ziehen bedienst du jeweils ein Display. Die Szenarioauswahl wirkt
auf die sichtbaren Versionen, soweit sie das Szenario unterstützen.
**Zurücksetzen** leert auch deren virtuelle Sticker.

In der aktuellen Version ziehst du vom unteren Displayrand nach oben.
Die Geste funktioniert auch in den Spulendetails und in Dialogen. **Updates**
öffnet die Update-Seite. Ziehe vom oberen Rand nach unten, um eine Ebene
zurückzugehen.

Die Spulenübersicht öffnest du durch Auflegen von Bambu oder Prusament. Die Referenz unterstützt Deutsch und die bisherigen
drei Betriebsarten. Bei neueren Szenarien zeigt die Vergleichsseite unter
jedem Display den dort aktiven Zustand.

## Firmware-Update simulieren

1. Öffne **Gerätestatus → Updates** und wechsle von **Stabil** auf **Beta**.
2. Wähle im Simulator unter **OTA-Demo** den gewünschten Ausgang.
3. Tippe auf **Update installieren** und dann auf **Jetzt installieren**.
   Während der Installation sind die Bedienelemente gesperrt.
4. Bei Erfolg siehst du die Vorbereitung, den Fortschrittsbalken und den
   fünfsekündigen Countdown. Danach zeigt der Simulator die Demo-Version als
   installiert an. Bei einem Fehler kannst du mit **Erneut prüfen** neu starten.

Der Simulator lädt keine Firmware herunter und greift auf kein Gerät zu.
**Simulation zurücksetzen** stellt die ursprüngliche Version und den stabilen
Kanal wieder her. Dabei wird auch der virtuelle NFC-Sticker geleert.

## Neue Spulen und Webaufträge lokal testen

Mit **Plugin Demo** bleibt **••• → Sticker leeren** auch nach dem Abnehmen des zugeordneten Stickers verfügbar. Lege denselben Sticker wieder auf und bestätige das Leeren. **Fertig** führt zum Startbildschirm. Dort kannst du den leeren Sticker einer anderen oder einer neuen Spule zuordnen. Das **×** oben rechts schließt die Spulen- oder Lagerortansicht. Der Pfeil oben links führt in mehrstufigen Dialogen einen Schritt zurück.
Beide verwenden Beispieldaten. Der Simulator verbindet sich nicht mit FilaMan.

- **Neue Spule anlegen** öffnet die Auswahl von Hersteller, Material und Farbe.
  Für Prusament PLA Galaxy Black und Bambu Lab PLA Basic Black gibt es
  Beispielbilder. Den Lagerort per Liste oder simuliertem Lagerort-Tag wählen
  und die Füllmenge mit den Tasten in 50-g-Schritten ändern. **Weiter**
  öffnet die Aufforderung zum Auflegen eines leeren NFC-Stickers. Erst nach
  Bestätigung legt FilaMan die Spule an. Spool Scanner schreibt die Spulen-ID,
  prüft sie und ordnet den Sticker zu. **Fertig** zeigt die Spule an.
  Nach einer Unterbrechung denselben Sticker erneut auflegen.
- **FilaMan-Webauftrag · Spule #42** in der lokalen Seitenleiste simuliert
  eine bereits von FilaMan geprüfte Anforderung. Sticker auflegen, am
  Display bestätigen oder abbrechen. Die öffentliche Demo hat keine Seitenleiste.
- **Simulation zurücksetzen** leert den virtuellen Sticker und den Testbestand.

## Plugin-Status prüfen

Wähle **Kein Tag** und ziehe das Display vom unteren Rand nach oben.
Wechsle bei geöffnetem Gerätestatus die **FilaMan-Verbindung**. Ziehe von
oben nach unten, um den Hinweis auf dem Startbildschirm zu prüfen.

| Szenario | Erwartete Anzeige |
| --- | --- |
| Plugin Demo | Filamentabgleich, NFC-Schreiben, Sticker leeren, Webaufträge und neue Spulen |
| Plugin Demo-NFC | NFC-Schreiben für vorhandene Spulen am Gerät |
| Plugin Demo-Legacy | Import und Archivierung verfügbar, Updatehinweis für NFC |
| Basismodus | Installation und Freigabe prüfen, keine Versionsangabe |
| Offline oder kein WLAN | SD-Kopie, zuletzt bekannte Version, kein NFC-Schreiben |
| Verbindungsprüfung | Prüfung läuft, keine Versionsangabe |
| Zugriff verweigert | Freigabe prüfen |

Der Offline-Modus übernimmt den zuletzt verbundenen Zustand. Nach dem
Basismodus bleibt die Plugin-Version leer und ein Import wird nicht angeboten.
Auf dem Gerät bestimmen die gemeldeten Funktionen die Freigabe.
Die Versionsnummer dient nur als Hinweis.

Vorgemerkte Lagerorte werden erst beim Wechsel in einen verbundenen
Modus synchronisiert. Die Archivbestätigung ist im Simulator eine Vorschau.

## Schnelltest

```sh
./scripts/test-simulator.sh
```

Der Befehl prüft die Tag-Formate und die Slint-Zustände beim Bambu- und
Prusament-Scan, im Offline-Modus sowie beim Schreiben, Rücklesen und erneuten
Scannen eines Stickers. Er benötigt weder einen laufenden Simulatorserver noch
einen Leser oder heruntergeladene Produktbilder.

Die Herstellerfotos werden beim ersten Start lokal unter `simulator/.images/`
zwischengespeichert. Die technischen Details bleiben verfügbar, wenn ein Foto
offline fehlt. [Bambu Lab PLA Basic](https://bambu-lab-jp.myshopify.com/products/pla-basic-filament?variant=45285045109028) ·
[Prusament PLA Galaxy Black](https://www.prusa3d.com/en/product/prusament-pla-prusa-galaxy-black-1kg-nfc/)

### Filamentabgleich

Im Entwicklermodus öffnen **Import · ähnliche Filamente** und **Import · kein Treffer**
die beiden Entscheidungsansichten mit Beispieldaten. Die Auswahl und Bestätigung
laufen lokal. Der Simulator sendet keine Daten an FilaMan.
