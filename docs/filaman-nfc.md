# FilaMan-Spulenidentität und eigene NFC-Tags

Spool Scanner verwendet die Spulen-ID der verbundenen FilaMan-Instanz für Bestandsaktionen. Die vorhandenen `external_id`-Werte `bambulab:<Tray-UUID>` und `openprinttag:<Instanz-UUID>` bleiben mit den bestehenden Spulen verknüpft. Originaltags liest Spool Scanner weiterhin mit ihren jeweiligen Lesepfaden. Ein zusätzlicher Sticker verweist auf denselben Spuleneintrag.

## Umsetzung

1. Vorhandene Spulen über ihre bisherigen Kennungen finden. Einen Type-2-Spulentag nur dann als Inventareintrag öffnen, wenn die Chip-UID und die Spulen-ID in FilaMan oder im Cache derselben Instanz übereinstimmen.
2. Auf dem Gerät eine vorhandene Spule scannen und den Schreibmodus öffnen. Zielsticker vor der Bestätigung prüfen. NTAG213/215/216 in ihren jeweiligen Nutzdatengrenzen unterstützen. Die `spool_id` als NDEF-MIME-Record `application/json` mit FilaMan-kompatiblem Stringwert speichern. Andere Nutzdatenformate nur lesen.
3. Die Chip-UID erst nach vollständiger Rücklesekontrolle mit der vorhandenen Spule verknüpfen. Die erste Zuordnung erfolgt online. Belegte UIDs und volle RFID-Slots melden. Bei einem Netzwerkfehler nach erfolgreichem Rücklesen die Verknüpfung erneut versuchen, ohne den Tag erneut zu schreiben.
4. Dieselbe Lagerort-Aktion für Bambu, OpenPrintTag und eigene Spulentags anbieten. Ein gescannter Lagerort-Tag wählt den vorhandenen Lagerort für die aktuell erkannte Spule aus. Bekannte Spulen offline anhand ihrer FilaMan-ID verschieben und die Änderung später synchronisieren.

Nach einem Schreibabbruch kann der bestätigte Sticker im offenen Schreibdialog
erneut aufgelegt werden. Spool Scanner prüft dieselbe UID und den erwarteten
Zwischenstand und fordert eine erneute Bestätigung. Nach einem Neustart steht
dieser Zwischenstand aus dem Schreibdialog nicht mehr zur Verfügung.

Offline-Aufträge gelten für die FilaMan-Registrierung, unter der sie erstellt
wurden. Spool Scanner bewahrt ältere Aufträge ohne erkennbare Registrierung auf.
Ein neuer Scan mit bestätigtem Lagerort löst den Vorgang für die aktuelle
Registrierung aus. Die Warteschlange nutzt zwei abwechselnd beschriebene
SD-Dateien und lädt beim Start die jüngste gültige Version.

## FilaMan-Basismodus

Ohne autorisiertes FilaScan Import verwendet Spool Scanner das native Inventar und
die native Lagerort-API. Bereits vorhandene Spulen werden anhand ihrer
bestehenden Kennungen gefunden. Für neue Lagerortänderungen braucht das
Gerätetoken die Berechtigung `spool_events:create_move_location`. Import,
Archivierung und der Schreibdialog für
NFC-Sticker werden über die jeweils gemeldete Plugin-Funktion freigeschaltet.
Vorhandene Plugin-Aufträge bleiben bis zur späteren Synchronisierung gespeichert.

## Abnahme

- Codec-Tests decken leere, fremde und defekte NDEF-Inhalte, alte `sm_id`-Felder, numerische und String-IDs, Lagerort-Tags und Kapazitätsgrenzen ab.
- Plugin-Tests decken autorisierte Geräte, Wiederholungen, UID-Konflikte, belegte RFID-Slots und bestehende Importkennungen ab.
- Firmware auf beide Reader-Treiber bauen. Auf einem Gerät am USB-Port Start und Reader-Erkennung prüfen. Für einen physischen Schreibtest eine registrierte Testspule und einen bereitgehaltenen, beschreibbaren NTAG verwenden.
- Beim Hardware-Rundlauf Originaltag und NTAG abwechselnd scannen. Beide müssen dieselbe Spulen-ID und denselben Lagerort öffnen. Bei einem Tag-Wechsel oder Fehler beim Rücklesen darf keine Zuordnung entstehen. Nach einem Schreibabbruch denselben Sticker erneut auflegen und den Schreibvorgang bestätigen. Bei einem Verbindungsabbruch nach dem Rücklesen muss erkennbar sein, ob die Zuordnung für später gespeichert wurde oder der Sticker erneut aufgelegt werden muss.
- Im Basismodus eine vorhandene Spule erkennen und per ID verschieben. Auch eine zwischengespeicherte Änderung synchronisieren und eine bereits ausgeführte Änderung beim Wiederholen überspringen.
