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

Die Oberfläche läuft standardmäßig auf [127.0.0.1:8787](http://127.0.0.1:8787/).
Mit `--port 8788` lässt sich ein anderer lokaler Port wählen. Der Simulator
endet mit Strg+C im Terminal.

1. Im angezeigten Touchscreen **NFC-Sticker schreiben** antippen und die
   gewünschte Spule wählen. Alternativ unter **Tag am Lesegerät** Bambu Lab PLA
   Basic Schwarz (RFID, FilaMan #42) oder Prusament PLA Galaxy Black
   (OpenPrintTag, FilaMan #73) auflegen und den Schreibdialog über ihren Standort
   öffnen. Die Spulendaten verwenden dieselbe Anzeigeformatierung wie die
   Firmware. Das Prusament-Beispiel wird aus einem OpenPrintTag-Beispieldatensatz
   dekodiert. Bambu verwendet vorbereitete Daten einer Beispielspule.
2. Unter **Tag am Lesegerät** den **NTAG-Sticker** auflegen und auf dem
   Display bestätigen. Der Status neben dem Display unterscheidet zwischen
   geschriebenem NDEF und erfolgreicher Zuordnung.
3. Für eine Unterbrechung oder falsches Rücklesen vor der Bestätigung unter
   **Nächster Schreibfehler** einen Fehler wählen. Nach einem Schreibabbruch
   denselben NTAG erneut auflegen. **Simulation zurücksetzen** stellt den
   leeren Sticker wieder her.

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
