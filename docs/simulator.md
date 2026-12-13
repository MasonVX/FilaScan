# FilaScan-Simulator

## Plan

1. Die vorhandenen Slint-Dateien mit dem Software-Renderer am Rechner laden.
   Eine lokale Browserseite zeigt das 480 × 320-Display und leitet Klicks an
   Slint weiter. Die Bedienelemente neben dem Display simulieren Hardware und
   Netzwerkzustand.
2. Einen virtuellen Leser mit wiederverwendbarem NTAG-Speicher anlegen.
   FilaScan verwendet in Firmware und Simulator denselben NDEF-Codec, dieselbe
   Sticker-Prüfung und dieselbe Reihenfolge für die Schreibseiten.
3. Lokale FilaMan-Spulen und ihre UID-Zuordnung simulieren. Online, Plugin
   ohne NFC und offline auswählbar machen. Eine Unterbrechung, einen UID-Wechsel
   und fehlerhaftes Rücklesen reproduzierbar auslösen.
4. Den kompletten Ablauf vom Öffnen des Slint-Schreibdialogs bis zum erneuten
   Lesen des zugeordneten Stickers prüfen. Auch überprüfen, dass eine
   fehlgeschlagene Rücklesekontrolle keine Zuordnung erzeugt.

Der Simulator verwendet Beispieldaten im Arbeitsspeicher. Reichweite, RF-Timing
und echte PN5180-/PN532-Kommunikation werden auf dem Gerät geprüft. Die
Webkonfiguration und die FilaMan-API des Geräts sind unabhängig vom Simulator.

## Starten

Voraussetzungen sind ein stabiles Rust-Toolchain ab 1.90 und Python 3.

```sh
./scripts/run-simulator.sh
```

Die aktuelle Oberfläche läuft auf [127.0.0.1:8788](http://127.0.0.1:8788/).
Mit `--port PORT` lässt sich ein anderer lokaler Port wählen. Der Simulator
endet mit Strg+C im Terminal.

1. Im angezeigten Touchscreen **NFC-Sticker schreiben** antippen und die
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

## Plugin-Status prüfen

Wähle **Kein Tag** und ziehe das Display vom unteren Rand nach oben.
Wechsle bei geöffnetem Gerätestatus die **FilaMan-Verbindung**. Ziehe von
oben nach unten, um den Hinweis auf dem Startbildschirm zu prüfen.

| Szenario | Erwartete Anzeige |
| --- | --- |
| Plugin 0.3.0 | Verbunden, NFC-Schreiben verfügbar |
| Plugin 0.2.1 | Import und Archivierung verfügbar, Updatehinweis für NFC |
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
