# Spool Scanner

Spool Scanner turns a WT32-SC01 Plus with a PN532 or PN5180 into a standalone
filament spool reader. Hold a spool against the reader to see its material,
color, product image and spool parameters, and optionally manage it in FilaMan.

The display and web interface support English and German. This README describes
**Spool Scanner 1.0**. See [Installation](#installation) to upgrade your device.

[Try the interactive demo](https://masonvx.github.io/spool-scanner-firmware/demo/) without hardware.
The demo runs the stable firmware’s native Slint UI code in your browser via
WebAssembly. NFC, FilaMan and firmware updates are simulated. The channel
switcher offers the beta demo when a newer beta is available. Otherwise the
beta URL redirects to the stable demo.

### Upgrading from FilaScan

Use OTA or leave **Erase device** unchecked in the USB installer. Keep the
same microSD card. The scanner reuses your saved Wi-Fi network, FilaMan
registration, inventory and existing NFC stickers. No re-pairing is needed.

If setup mode opens, select **Spool Scanner** on your phone or computer.
Older firmware advertises **FilaScan**. The local address remains
`filascan.local` and firmware downloads keep their `FilaScan-` filenames.

## Which features need the Spool Scanner plugin?

**Update the plugin and firmware together.** Spool Scanner plugin 1.0.0 or
newer must provide `/api/v1/devices/spool-scanner/`. The legacy FilaScan
plugin through 1.0.1 uses the old prefix. There is no fallback to those routes.
Native FilaMan features remain available with the corresponding device permissions.

| Task | Standalone | FilaMan without plugin | FilaMan with [Spool Scanner](https://github.com/MasonVX/spool-scanner-plugin) |
| --- | --- | --- | --- |
| Read Bambu Lab or OpenPrintTag factory tags and view spool details | Yes | Yes | Yes |
| Find an existing spool by its factory tag or assigned FilaMan sticker | No | Yes | Yes |
| Move a spool using the touchscreen or an assigned location tag | No | Yes, with move permission | Yes |
| Queue moves offline using the cached inventory on microSD | No | Yes | Yes |
| Import a new Bambu Lab or OpenPrintTag spool | No | No | Yes, online |
| Archive a spool | No | No | Yes, online |
| Write a sticker for a regular storage location without an identifier | No | No | Yes, online |
| Write and assign a blank NTAG213, NTAG215 or NTAG216 sticker | No | No | Yes, online |
| Arm automatic printer slot assignment after scanning a registered spool | No | No | Yes, online |
| View a registered location sticker and its last known spool count | No | Yes | Yes |
| Clear a Spool Scanner location sticker | No | No | Yes, online |
| Clear a Spool Scanner spool sticker | No | No | Yes, online |

### Optional spool labels

With Label Printer 0.4.0 or later, grant the registered device print access
and share the desired templates in FilaMan. The device needs `spools:read`.
Manual printing works independently of the scanner plugin.

Swipe up and choose **Label printer** to check status, select a template and
enable **On creation**. This defaults to off. Preferences on microSD apply to
the current server and device registration. From a registered spool choose
**••• → Print label** to confirm one label with an optional one-time template.

Only a confirmed, first online creation can trigger automatic printing.
Rescans, moves and offline synchronization never trigger a print. Inventory
operations remain independent. Check the physical printer before requesting
another label if delivery is uncertain. Spool Scanner never queues or retries prints.

Spool Scanner supports [creating a spool from the FilaMan catalog](docs/filaman-new-spool.md)
and starting a sticker write from FilaMan. Both require an online scanner
authorized in the Spool Scanner plugin.

Both readers support Bambu Lab tags and the listed NFC stickers. OpenPrintTag
requires the **PN5180**. Factory tags are read-only.

Swipe up from the bottom edge to open **Device status** and see which features
are available with your current connection, permissions and plugin version.

## Installation

Connect a **WT32-SC01 Plus with 16 MB flash** by USB and open the
[online installer](https://masonvx.github.io/spool-scanner-firmware/) in Chrome or Edge on a
computer. It guides you through installation, with an option to retain existing
Spool Scanner settings. No local build tools are required.

The installer uses the latest stable release. To upgrade from the 0.3.0
beta series, swipe up, open **Firmware**, select **Stable** and confirm the
update. Keep the device powered until it restarts.

For [FilaMan integration](#filaman-integration), insert a FAT-formatted microSD
card. Enter the registration code from FilaMan in the scanner's web interface
and enable the integration. For plugin features, also install
[Spool Scanner](https://github.com/MasonVX/spool-scanner-plugin) in FilaMan and
authorize the scanner in the plugin settings.

## Portable enclosure

The [portable RFID reader project on MakerWorld](https://makerworld.com/en/models/3291128-rdif-reader-portable#profileId-3734282)
provides a printable enclosure for the scanner.

<img src="docs/images/filascan-portable.png" alt="Spool Scanner in a portable black enclosure showing a scanned Bambu Lab spool" width="420">

## Project background

Spool Scanner is a new application built on the code foundation of
[SpoolEase](https://github.com/yanshay/SpoolEase), via the
[mybesttools fork](https://github.com/mybesttools/SpoolEase). Its spool-reader
interface and FilaMan workflows were developed independently. It is a community
project, not affiliated with Bambu Lab or the SpoolEase maintainers.

## Functionality in detail

Spool Scanner reads Bambu Lab factory MIFARE Classic 1K tags. With a PN5180 it also
reads OpenPrintTag NFC-V tags containing an NDEF record with the
`application/vnd.openprinttag` MIME type. Spool Scanner only reads these factory tags. The PN532 does not support the ISO/IEC 15693 protocol required by
OpenPrintTag.

OpenPrintTag data is decoded independently from the Bambu format and converted
to the same internal filament model. The display uses the brand, material,
colors, weights, dimensions, temperature ranges and drying parameters that are
present on the tag. A separate NDEF URI or Smart Poster URI is decoded and
reported in the diagnostics when present. Unknown CBOR fields and unsupported
additional NDEF records are skipped without rejecting an otherwise valid tag.
The parser is tested against the official OpenPrintTag sample for specification
revision `7e09cc3` and has also been verified with a physical Prusament tag.

OpenPrintTag defines exact color values but no separate marketing color-name
field. For Prusament tags, Spool Scanner uses the manufacturer's material-name suffix
when it contains a product variant (for example, `PLA Galaxy Black` becomes
`Galaxy Black`). Other manufacturers use a localized approximate color family
calculated from the RGB value until a manufacturer-specific resolver is added.
Tap the product image or the color swatch to view it full screen. Tap again
to return. Two-color spools show both colors side by side. Open **••• → Spool
details** to see the identifiers, RGBA values, print settings and additional
tag data in a scrollable table, even when working offline.
Bambu-specific color codes are shown only for Bambu tags.
Long manufacturer and material names wrap onto two lines on the device display.

For Bambu tags, the device display shows:

- official Bambu material/product name
- filament type, material ID and variant ID
- official Bambu color name and Bambu color code
- raw RGBA color value
- the matching Bambu product image when Wi-Fi or an SD cache is available
- a large color preview, including a second color when present
- nominal filament weight
- filament diameter and plausible length
- nozzle and bed temperatures
- drying temperature and duration
- production date
- 16-byte tray UID and RFID tag UID

Bambu block 10 is unreliable for physical dimensions. Spool Scanner omits its width
and lets the import plugin use the selected filament profile. OpenPrintTag
imports include extra measurements and further colors when the plugin advertises
`openprinttag_metadata`. A tag without diameter needs a matching catalog product.

The display and configuration page support English and German. The selected
language is stored on the SD card. Bambu color names use the corresponding
language field from the downloaded BambuStudio catalog, with English as the
fallback when a translation is missing. Bambu product and material names such
as `PLA Matte` remain unchanged. Technical diagnostic logs remain in English.

Swipe up from the handle at the bottom edge to open **Device status** from the reader,
a spool or a dialog. The menu shows the available FilaMan features, queued
changes and installed firmware version. Select **Updates** to check the
configured GitHub OTA channel. Installation requires explicit confirmation
on the device or in the protected web interface. Swipe down from the top
edge to go back one level. The menu is locked during NFC writes and firmware
installation.

The web interface includes a live diagnostic log for RFID detection, retries,
read failures and successful spool mappings. Every successful scan prints the
relevant decoded fields. Bambu scans also include a hexadecimal dump of every
payload block read from the tag.
Authentication keys and Wi-Fi credentials are not logged. The in-memory log
retains the most recent 120 lines and is cleared when the device restarts.

The tag stores raw identifiers and values. Spool Scanner downloads the official
[`filaments_color_codes.json`](https://github.com/bambulab/BambuStudio/blob/master/resources/profiles/BBL/filament/filaments_color_codes.json)
catalog directly from BambuStudio. The catalog is validated before use and
cached as `/filascan/catalog/catalog.jsn` on the SD card. It supplies the official
filament type, color name and five-digit Bambu color code. The lookup primarily
uses the RFID material ID and variant color code, with the RFID color value and
the existing compact legacy mappings as fallbacks. Unknown entries remain
readable through their raw identifiers and hexadecimal color values.

Automatic catalog updates run once every 24 hours while Wi-Fi is available.
The source URL, automatic updates and a manual update action are available on
the protected configuration page. Only direct HTTPS URLs on
`raw.githubusercontent.com` are accepted. A failed download or invalid JSON
does not replace the last valid SD-card cache.

For a recognized five-digit Bambu product code, Spool Scanner queries Bambu's EU
Store `globalSearchV2` API. It accepts only one exact search result and uses the
highlighted SKU's first `mediaFiles` product image, matching the resolver used
by the FilaMan Bambu Lab plugin. The selected CDN image is requested as a
240-pixel JPEG and shown beside the color preview. No product-page scraping or
static product-image mapping is included in the firmware.

Store API and image downloads use HTTPS with certificate validation, restricted
Bambu hosts, response-size limits and image-dimension checks. If Wi-Fi is
unavailable, the product code is unknown or the lookup fails, the spool data
and color preview remain available without an image.

Product images are not stored in device flash. With an SD card installed,
Spool Scanner checks `/filascan/images/<product-code>.jpg` before contacting the
Bambu Store API. A valid cache hit is displayed without a network request and
survives restarts and firmware updates. Invalid JPEG files are ignored and
downloaded again when Wi-Fi is available. Cached images do not expire or refresh
automatically; delete the corresponding file or the complete
`/filascan/images/` directory to force a new download. Without an SD card, the
downloaded image is kept only for the current display session and the next scan
must fetch it again. Product images remain Bambu Lab content and are retrieved
at runtime; they are not included in the firmware image.

Product enrichment is separate from tag decoding. Bambu product images use the
existing Bambu resolver. For OpenPrintTag, Spool Scanner derives the database brand
and material slugs from the tag's brand and material names and requests the
fixed public endpoint at `https://database.openprinttag.org`. The returned
material JSON may supply missing colors and temperature parameters, plus tags,
certifications, density, hardness and transmission distance. Values present on
the NFC tag take precedence. A missing or unreachable database entry never
prevents the tag data from being displayed.

OpenPrintTag material metadata is cached under
`/filascan/optag/<material-hash>.jsn`. The first supported photo URL is accepted
only from `files.openprinttag.org`, requested through its 240-pixel JPEG image
endpoint and cached as `/filascan/optag/<material-hash>.jpg`. Both hosts use
validated HTTPS, fixed host allowlists and response-size limits. Cached data is
used without Wi-Fi and survives restarts and firmware updates. Cache files do
not expire automatically. The OpenPrintTag database base URL is intentionally
fixed and is not exposed as a configuration setting.

### FilaMan integration

Spool Scanner can add a recognized Bambu or OpenPrintTag spool to a separate
[FilaMan](https://github.com/Fire-Devils/filaman-system) instance. Bambu uses
`bambulab:<TRAY_UUID>` as its external ID; OpenPrintTag uses
`openprinttag:<instance-uuid>`. These external IDs still identify existing imports.
Once a spool is resolved, Spool Scanner uses its FilaMan spool ID for inventory
actions. Original-tag imports omit the physical chip UID.

#### Basic mode

In basic mode, Spool Scanner matches factory tags by external ID. For an assigned
FilaMan sticker, both the spool ID and the chip UID must match the inventory.
Once verified, the sticker shows the filament, color, remaining weight, print
and drying temperatures, and a supported product image when available. These
values come from FilaMan. Offline, the scanner uses cached details for up to 128 tagged spools.
Existing stickers do not need to be rewritten.

Moving a spool through the native FilaMan API requires the device permission
`spool_events:create_move_location`. The configuration page shows **Basic mode**
or **Spool Scanner** after checking the connection.

#### Writing an NFC sticker

On a recognized spool, open **•••** and select **Add sticker**, or open **Write NFC sticker**
from the idle screen, choose **Spool sticker** and select an existing spool. Place a blank NTAG213,
NTAG215 or NTAG216 sticker on the reader and confirm the displayed spool and
tag. Spool Scanner writes and verifies the spool reference, then sends the sticker UID
to the Spool Scanner plugin for that existing spool. This requires
an authorized device and an online connection for the
first assignment. A UID owned by another entry or a full pair of RFID slots
is reported as a conflict.

Use a dedicated sticker. Spool Scanner checks the first 64 bytes of user memory
for a blank sticker. Data farther back may remain on the chip and become
hidden from other NFC apps. Before writing, Spool Scanner checks the UID, write
protection and target pages. It reads those pages back before assignment.

Keep the sticker in place. Spool Scanner makes up to three attempts to write or
clear it, checking the UID, protection and page contents before each attempt.
It skips data pages that already match and stops if it detects a different
sticker or unexpected data. If prompted, keep the dialog open and present
the same sticker again. If assignment fails after verification, the display tells you
whether Spool Scanner saved it for automatic retry or you need to scan the sticker
again.

#### Reusing a sticker

With the scanner plugin online, scan the sticker and choose
**••• → Clear sticker**. The option remains available after you lift the
sticker. Put the same sticker back and confirm on the device. Spool Scanner
checks the UID, erases the Spool Scanner record, verifies the result and releases
that UID in FilaMan. The spool, its history and any second sticker are kept.
This works for active and archived spools. Archiving alone leaves the sticker assigned.

If writing is interrupted, keep the dialog open and present the same sticker.
If release fails after readback, retry in the dialog or check the RFID slot
in FilaMan before using the sticker again. Factory tags and detected foreign records cannot be cleared. **Clear sticker** removes the
Spool Scanner reference only. It does not erase the entire chip.

Choose **Done** to return home. Use **Write NFC sticker** or **Create new spool**
to assign the empty sticker. Tap × in the top right of a spool or location screen to return home.

#### Clearing a location sticker

From the home screen, scan a registered location sticker on its own. The
scanner shows the location and the active spool count from its last inventory
sync, even offline. To clear a Spool Scanner location sticker, connect to FilaMan
with the scanner plugin, choose **••• → Clear sticker** and
confirm with the same sticker on the reader. Spool Scanner verifies the empty
record before releasing its UID. The location and its spools stay in place.
If the release fails, retry in the dialog before reusing the sticker.

#### Moving, importing and archiving spools

To label a shelf, open **Write NFC sticker → Location sticker** while online
with the scanner plugin. Select a regular FilaMan location without an identifier,
place a blank NTAG213, NTAG215 or NTAG216 on the reader and confirm. Spool Scanner
reads the sticker back before registering its UID with FilaMan.

Scan the spool, wait for its details and replace it with the location sticker.
The move starts immediately, without opening a menu. Scan the spool again
before moving it elsewhere. For a new factory spool waiting for a storage
location, scanning the location sticker confirms the import. See the [implementation and test plan](docs/filaman-nfc.md).

After a scan, Spool Scanner first checks whether that source identity is already registered.
For an existing spool, its current location appears as a button in the spool
view. Pressing it opens the location selector; choosing another regular
location moves the existing spool and records the change through the FilaMan
plugin when it supports location management, or the native FilaMan device API
in basic mode. With the plugin, the dialog can archive an existing spool after
confirmation and select a storage location before creating a new spool.
Bambu AMS locations whose identifier starts with `bambulab` are excluded. The
spool is created only after the user chooses a regular storage location; Cancel
leaves FilaMan unchanged.

For new factory spools the scanner needs the plugin advertising `import_review`.
It previews the scan with `POST /api/v1/devices/spool-scanner/match-spool`.
A unique, compatible match allows automatic import. Otherwise compare up to
five suggestions, browse the same manufacturer's material in the catalog or
confirm a new filament. Creating a filament requires a known diameter.
Closing with **×** leaves the inventory unchanged. Saving uses `/import-reviewed`
and checks the decision against the current catalog. Older plugins can still
move known spools. Offline imports needing review stay on the SD card.
Scan the spool again online to resolve them.

#### Automatic printer slot assignment

Enable Auto-assignment for the scanner in FilaMan's device settings. Scan an
active, registered spool online, then load it before the device timeout expires.
For a new import, scan again after creation. Offline scans are never replayed.
The web console reports whether a driver was armed. This is a pending assignment,
not confirmation of a move.

The Bambu driver can update FilaMan in read-only mode. If the AMS reports no
material type, set it manually on the printer before timeout. Only change the
intended slot while a scan is pending. The driver accepts the first qualifying
change without checking that the reported material matches the scan.

#### Device registration

Create a device in FilaMan, then enter its six-character one-time registration
code on Spool Scanner's protected
web page. Spool Scanner exchanges the code through
`POST /api/v1/devices/register`, validates the returned
`dev.<device-id>.<secret>` token and stores it on the SD card. The one-time code
is never stored or written to the diagnostic log. The permanent token is never
returned to the browser after it has been stored. The configuration page shows
only the registration state and non-secret device identity. **Log out** removes
the credential from Spool Scanner but does not delete or revoke the device in
FilaMan.

Authorize the registered device on the plugin's FilaMan configuration page to
enable plugin features. Spool Scanner shows its name when supplied by the plugin
and the numeric device ID otherwise. FilaMan integration is disabled by default.
The connection test checks the native spool and location lists. Spool Scanner probes
the plugin separately after a successful heartbeat and enables the capabilities
the plugin reports.

While a device is registered, Spool Scanner sends the official FilaMan device
heartbeat every 60 seconds. The heartbeat reports the local IPv4 address and
updates the device's last-seen timestamp, allowing FilaMan to show its current
online state and network address. Heartbeats are skipped while another FilaMan
operation is active. FilaMan marks a device offline after three minutes without
a heartbeat.

Spool Scanner also maintains an offline inventory from the existing paginated
`GET /api/v1/spools` and `GET /api/v1/locations` routes. The active spool IDs,
locations, canonical external IDs and native RFID assignments are kept in RAM. A deterministic JSON
snapshot is written to the SD card only when its serialized contents change;
unchanged refreshes cause no SD write. The first refresh runs after FilaMan is
reachable, then at a reduced interval and after queued changes are synchronized.
In the protected web configuration, **Spools per request** controls both
inventory refresh and online spool lookup. It defaults to 10 on new and
existing installations and accepts 1–50. Smaller pages reduce the size of
each response while keeping the same inventory coverage of up to 5,000 active
spools. After changing the setting, Spool Scanner refreshes the inventory at the
next successful heartbeat.

When Wi-Fi or FilaMan is unavailable, the cached inventory is used to identify
known spools and display their last synchronized location. Choosing a storage
location creates or replaces one pending operation for that spool on the SD
card. Existing-spool moves are queued by the FilaMan spool ID. Pending sticker
assignments are stored separately within the queue and include the sticker UID. Once
the heartbeat recovers, existing-spool moves are synchronized through the
location API available in the active mode. Queued imports and sticker assignments
wait for the required plugin capability. Successful operations are removed from
the queue and the inventory snapshot is refreshed. Before replaying a native
move, Spool Scanner checks the current location and skips a move that already arrived.

The configuration page reports whether FilaMan is online, the number of cached
spools and locations, and the number of pending operations. Offline storage
requires an SD card and a previously downloaded location list. RFID decoding
and spool display continue to work without either FilaMan or an SD card.

For HTTPS, Spool Scanner validates the server certificate against the configured
PEM CA before sending the token or spool data. Direct HTTP URLs are also
supported for trusted local networks and do not require a CA certificate; the
token and spool data are then transmitted without transport encryption.
Settings are stored on the SD card.

Spoolman support may be implemented as a separate integration later.

## Hardware

Supported hardware:

- WT32-SC01 Plus with ESP32-S3 and 16 MB flash
- PN532 or PN5180 RFID reader connected over SPI
- ESP32-S3 USB JTAG/serial interface for flashing
- FAT-formatted microSD card for offline FilaMan operations, registration data,
  catalog metadata and product image caches; RFID scanning itself does not
  require the card

### PN532 wiring

| PN532 signal | ESP32-S3 GPIO |
|---|---:|
| IRQ | 14 |
| SCK | 13 |
| MOSI | 11 |
| MISO | 12 |
| CS | 10 |

The PN532 backend uses SPI mode 0 on the shared 500 kHz reader bus. Display,
touch and board wiring follow the original
[SpoolEase Console hardware documentation](https://docs.spoolease.io/docs/build-setup/console-build).

### PN5180 wiring

Spool Scanner supports the common `PN5180-NFC R1.1-170710` module. Connect both
power rails shown on that module.

| PN5180 signal | WT32-SC01 Plus |
|---|---:|
| +5V | Extended I/O pin 1 (+5V) |
| +3.3V | Debug header +3.3V |
| RST | GPIO 21 (Extended I/O pin 8) |
| NSS | GPIO 10 |
| MOSI | GPIO 11 |
| MISO | GPIO 12 |
| SCK | GPIO 13 |
| BUSY | GPIO 14 |
| GND | GND |

Leave `GPIO`, `IRQ`, `AUX` and `REQ` disconnected. The PN5180 uses SPI mode 0,
MSB first. The shared bus starts at 500 kHz for reliable detection of either
reader. The PN532 backend reverses its wire bytes in software as required by
the PN532 SPI protocol.

At startup, Spool Scanner resets GPIO 21 and validates the PN5180 product, firmware
and EEPROM versions. A valid response selects the PN5180 backend. Otherwise it
starts the PN532 backend using GPIO 14 as its IRQ input. Only one reader module
may be connected at a time.

The PN5180 backend retains successfully decoded payload blocks across retries.
It allows up to five payload attempts but stops after two consecutive attempts
without reading another block. A tag is considered removed after 750 ms of
confirmed absence, and persistent transient activation errors trigger an RF
field refresh after two seconds.

Automatic detection is the default. A build can force one backend when needed:

```bash
FILASCAN_RFID_READER=pn532 ./scripts/build-firmware.sh
FILASCAN_RFID_READER=pn5180 ./scripts/build-firmware.sh
```

Any other value, or an unset variable, selects automatic detection. The
explicit PN5180 mode does not fall back to PN532 when detection fails.

## Web interface

The web interface provides language selection, Wi-Fi configuration, Bambu
catalog update settings, FilaMan integration settings, firmware updates and a
read-only live diagnostic log. It contains no local inventory, printer, MQTT,
scale or filament-management settings.

When no Wi-Fi credentials are stored, Spool Scanner creates an access point named
`Spool Scanner`. Connect to it and open:

```text
http://192.168.2.1/config
```

The display shows the temporary setup key. Enter that key on the configuration
page, enter the Wi-Fi SSID and password, then select **Save and restart**.

Wi-Fi credentials are stored in device flash. The configuration page remains
available through the device's local network address after provisioning.
When stored credentials are present but no Wi-Fi connection and IPv4 address
can be established within 60 seconds after startup, Spool Scanner starts its setup
access point at `http://192.168.2.1/config`. The stored credentials are retained.
This fallback is evaluated only during startup. If a connection that was
successfully established during startup is lost later, Spool Scanner retries that
network without enabling the setup access point; restart the device to open a
new 60-second fallback window.
The selected language, catalog settings, FilaMan settings and the last valid
downloaded catalog are stored on the SD card. Without an SD card, language
changes apply only to the current session, and a catalog can still be
downloaded into memory but cannot be retained across restarts. FilaMan
integration settings cannot be saved without an SD card.

The diagnostic log records the ESP32 reset reason at startup. This provides a
passive indication of power, software and watchdog resets after a restart; it
does not require a persistent USB or browser diagnostic connection.

### Firmware updates

Choose **Stable** (default) or **Beta** on the device's **Firmware update**
page or in the protected web interface. Both use the same setting, saved on
the device. Changing the channel on the display immediately checks that
channel. In the web interface, select **Check for updates** after switching.
Switching never installs firmware. Select **Install update** and confirm the
offered version to begin installation.
An installation requires a newer version than the running firmware. After
switching back to Stable, install the next newer stable release when available.
Whether you start the update on the device or on the web, the display
shows the target version, preparation and download/flash progress. Keep
the device powered on. A green check mark and 100% confirm the write,
followed by a five-second restart countdown. If installation fails, check
for updates again before retrying. The web interface and live diagnostic
log also report progress and errors.

OTA downloads use validated HTTPS and are written to the inactive application
partition. Wi-Fi is required, but an SD card is not. Settings in flash and files
on the SD card are not replaced. The first OTA-capable firmware must be flashed
over USB. Partition-table or bootloader changes still require the merged USB
image. A newly installed image is confirmed only after the core display, reader,
web and network tasks initialize; the ESP-IDF bootloader can otherwise return to
the previous application partition after a failed first boot.

The update channel is hosted entirely by GitHub at
`https://masonvx.github.io/spool-scanner-firmware/`. It hosts the USB web installer alongside
`ota.toml` for Stable, `ota-beta.toml` when a beta is published, and the matching
application images. The
current updater verifies the image size and CRC32 supplied by the HTTPS
manifest. Keep the merged release image available as a USB recovery path.

### Install from your browser

Open [Install Spool Scanner](https://masonvx.github.io/spool-scanner-firmware/) in Chrome or Edge on
a computer and connect a **WT32-SC01 Plus (ESP32-S3, 16 MB flash)** via a USB
data cable. No existing Spool Scanner installation or local build tools are needed.
The chip family is detected, but the specific display board is not.

Leave **Erase device** unchecked (the default) to preserve Wi-Fi settings on
Spool Scanner installations using the current partition layout. The installer writes
only the bootloader, partition table, OTA selection data and first application
slot. It resets the boot selection to that slot while leaving the settings
partitions untouched. Preservation is not guaranteed for other firmware or older
partition layouts; use **Erase device** for a fresh installation in that case.

Both modes leave the SD card untouched, including FilaMan device tokens and
queued offline operations. Erasing internal flash does not unregister the device
from FilaMan. After a fresh installation, Wi-Fi setup becomes available after
60 seconds without a connection.

The website workflow reuses the latest stable release assets and verifies their
checksums. Website-only changes do not require a firmware release. Future
firmware releases publish the installer and OTA channel together. Packaging
rejects unexpected partition layouts rather than risking stored settings.

## Building on macOS

Requirements:

- macOS; the current setup was tested on Apple Silicon
- [Homebrew](https://brew.sh/)
- the device connected over USB

Install the build tools and the pinned Espressif Rust toolchain:

```bash
./scripts/bootstrap-macos.sh
```

Build the release firmware:

```bash
./scripts/build-firmware.sh
```

The merged flash image is written to:

```text
build/FilaScan-esp32s3.bin
```

The same build also creates the application-only OTA image, `ota.toml`,
`SHA256SUMS` and `build-info.txt`. Local builds and GitHub Actions use the same
packaging script.

Flash the connected device:

```bash
./scripts/flash-device.sh
```

If no port is provided, the flash script automatically uses the only connected
USB serial device. It stops and lists the choices when multiple devices are
present. Flashing always rebuilds and refuses uncommitted firmware-source or
build-script changes, so every installed binary corresponds to a commit.

USB flashing writes `ota_0` and resets the OTA boot selection (`otadata`)
so an older update in `ota_1` cannot stay selected. Settings and SD data
are preserved.

Attach the serial monitor without resetting the running device:

```sh
./scripts/monitor-device.sh [/dev/cu.usbmodem...]
```

### Desktop simulator

The [simulator](docs/simulator.md) runs the device's Slint UI in a browser
using WebAssembly. Try virtual spools, write a simulated NFC sticker or test
an update without hardware. After the [one-time setup](docs/simulator.md#im-browser-ausprobieren),
run `./scripts/run-simulator.sh --wasm` and open the [local demo](http://127.0.0.1:8789/).
Use `?mode=dev` for additional connection states and error simulation.

## Codex development skills

Repository-scoped Codex skills are stored in `.agents/skills`:

- `filascan-ui` covers touchscreen and web UI changes, the Slint simulator, and
  focused UI checks.
- `filascan-device` covers firmware builds, committed-source flashing, safe
  serial monitoring and device diagnosis.
- `filascan-release` covers version metadata, release preflight, tag-triggered
  publication and OTA verification.

The skills provide project-specific decisions and safety rules. Deterministic
operations remain in `scripts/`, so they can be used directly and by CI without
Codex.

## Firmware releases

Write English [Conventional Commits](https://www.conventionalcommits.org/).
For example, `fix(nfc): retry interrupted sticker writes` becomes a bug fix in
the release notes. [git-cliff](https://git-cliff.org/) groups `feat`, `fix`,
`perf`, `revert` and breaking changes. Internal commits such as `test`, `docs`
and `chore(release)` are omitted. See [AGENTS.md](AGENTS.md) for examples.

Use Python 3, Git, the firmware toolchain and git-cliff 2.10.1 or `uvx` from
[uv](https://docs.astral.sh/uv/). The script uses an installed git-cliff or
runs the pinned version via uvx. Publishing also requires Git push access
and the GitHub CLI. Preview uses local tags and committed changes only.

```sh
./scripts/release.sh beta --dry-run
./scripts/release.sh stable --dry-run
```

**These commands publish** from a clean checkout.

```sh
./scripts/release.sh beta
./scripts/release.sh stable
```

| Channel | Source | Release notes |
| --- | --- | --- |
| Beta | HEAD including the current `origin/beta` | Changes since the previous beta, or since stable for a new cycle |
| Stable | Source already merged into `origin/main` | All changes since the last stable tag, including changes released in betas |

An active beta series advances numerically, for example from `beta.10` to
`beta.11`. Merge beta into main **with history** before promoting it to stable.
To promote a merged beta with a higher stable version, specify the target
explicitly, for example `./scripts/release.sh stable --version 1.0.0 --dry-run`.
After promotion, merge main back into beta to start the next cycle. Without
an active series, the default is the next patch. Use `--version 0.4.0` to
choose a new target, for example `./scripts/release.sh beta --version 0.4.0 --dry-run`.

The script generates both Cargo versions, the changelog and release notes,
commits them locally, tests the build and verifies checksums. Only then does
it push the branch and annotated tag atomically. GitHub Actions publishes
the release and OTA channel. The website deploys the tested browser demos for
the available release channels. See [recovery instructions](.agents/skills/filascan-release/references/publishing.md)
if a check fails.

## Continuous integration

The workflow in
[`firmware.yml`](.github/workflows/firmware.yml) builds the ESP32-S3 release
firmware on pushes to `main`, pull requests and manual runs. It uploads the
merged USB binary, an OTA application image, SHA-256 checksums, the OTA manifest
and build metadata as a GitHub Actions artifact. The build job has read-only
repository permissions. Successful builds on `main` populate the Rust
dependency cache, and the ESP toolchain is cached as soon as it is installed.
Release builds can restore both caches from `main`.

Tags matching `filascan-v*` run the same reproducible build and create a GitHub
release containing both firmware images, checksums, the OTA manifest, build
metadata and the tested browser demo. Tag a stable release from `origin/main`. Tag a beta such as
`filascan-v0.3.0-beta.1` from `origin/beta`. The website workflow publishes
both available channels and packages the browser installer from the stable release.
After a stable release is published, GitHub Actions syncs `main` into `beta`.
It fast-forwards when possible and preserves independent beta changes with a
merge. If a conflict or concurrent push blocks the sync, resolve it on `beta`
before the next beta release. The sync never force-pushes or creates a tag.

The release and branch sync jobs have repository write access. Only the Pages
job receives Pages write and OIDC token permissions. The Spool Scanner version in
`core/Cargo.toml` must match the version in the tag. GitHub Pages must use
**GitHub Actions** as its source in the repository settings before the first OTA
publication.

For website-only changes or a manual redeployment,
[`website.yml`](.github/workflows/website.yml) uses the verified binaries of
the latest available release in each channel. Firmware is compiled once per build. Each Pages upload has
a name unique to its deployment attempt, so a retry can locate the correct
package even when an earlier attempt's upload is still present.

## Repository structure

| Path | Purpose |
|---|---|
| `core/src/bambu_spool.rs` | Bambu tag parsing and local product mapping |
| `core/src/spool.rs` | Manufacturer-neutral filament model and product enrichment identity |
| `core/src/catalog.rs` | BambuStudio catalog download, validation and SD cache |
| `core/src/openprinttag_catalog.rs` | Fixed OpenPrintTag database lookup, tag-first enrichment and SD metadata cache |
| `core/src/filaman.rs` | FilaMan plugin HTTP(S) client and Bambu import payload |
| `core/src/image_loader.rs` | Restricted Bambu/OpenPrintTag image downloads, SD cache and JPEG decoding |
| `core/src/localization.rs` | Display and web language selection with SD persistence |
| `core/src/diagnostics.rs` | Bounded in-memory diagnostic log |
| `core/ui/` | Slint display UI |
| `core/static/` | Protected Wi-Fi, catalog, FilaMan and OTA configuration |
| `shared/src/reader.rs` | Reader selection and hardware-neutral event interface |
| `shared/src/pn532_reader.rs` | PN532 detection, ISO-A selection and read recovery |
| `shared/src/pn5180.rs` | PN5180 SPI, BUSY, ISO-A/MIFARE Classic and NFC-V driver |
| `shared/src/pn5180_reader.rs` | PN5180 protocol scan loop and payload reads |
| `shared/src/nfc.rs` | Shared Bambu key derivation and payload block definition |
| `formats/` | Hardware-independent OpenPrintTag decoder and FilaMan Type 2 NDEF codec |
| `scripts/` | macOS bootstrap, firmware build and flashing |

## AI-assisted development

OpenAI Codex was used to assist with source analysis, implementation, build
configuration and documentation. Changes are reviewed through the same build
and hardware testing process as other contributions.

## References

- [yanshay/SpoolEase](https://github.com/yanshay/SpoolEase)
- [mybesttools/SpoolEase](https://github.com/mybesttools/SpoolEase)
- [BambuStudio filament color catalog](https://github.com/bambulab/BambuStudio/blob/master/resources/profiles/BBL/filament/filaments_color_codes.json)
- [Bambu Research Group RFID Tag Guide](https://github.com/Bambu-Research-Group/RFID-Tag-Guide)
- [FilamentDB](https://db.filaman.app/)
- [FilaMan](https://github.com/Fire-Devils/filaman-system)
- [Amazon Trust Services certificate repository](https://www.amazontrust.com/repository/)
- [DigiCert trusted root certificates](https://www.digicert.com/kb/digicert-root-certificates.htm)
- [Let's Encrypt certificates](https://letsencrypt.org/certificates/)
- [NXP PN532](https://www.nxp.com/products/rfid-nfc/nfc-hf/nfc-readers/standard-performance-mifare-and-ntag-frontend:PN5321A3HN)
- [NXP PN5180](https://www.nxp.com/products/PN5180)
- [NXP AN12650: Using the PN5180 without library](https://www.nxp.com/docs/en/application-note/AN12650.pdf)
- [OpenPrintTag specification](https://github.com/OpenPrintTag/openprinttag-specification)
- [Spoolman](https://github.com/Donkie/Spoolman)

## License

Spool Scanner retains the inherited Apache License 2.0 with Commons Clause terms.
See [`LICENSE.md`](LICENSE.md).
