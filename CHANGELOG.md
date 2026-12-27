# Changelog

## 1.0.2 - 2026-12-27

### Bug fixes

- Use the new Spool Scanner firmware update and installer address

## 1.0.1 - 2026-12-27

### Breaking changes

- Require the Spool Scanner plugin with the new /devices/spool-scanner routes

### New features

- Rename the device and setup Wi-Fi to Spool Scanner while retaining existing settings

## 1.0.0 - 2026-12-27

### New features

- Trigger printer auto-assignment on online scans with FilaScan Import 0.5.0+
- Generate an interactive UI flowchart with Slint screenshots
- Write location stickers and scan them to move or import a spool
- Display location inventory and clear location stickers with FilaScan Import 0.6.0
- Review uncertain filament matches before saving scanned spools
- Move back and close actions into a shared touchscreen header
- Animate device status and show the FilaScan Import 0.7.0 requirement for new imports
- Print spool labels manually or on live creation with Label Printer 0.4.0
- Simplify device status with an animated control center and feature details
- Explain feature availability and label printer setup in device status
- Move the swipe handle with device status and dismiss all submenus on swipe down
- Show a FilaScan spool icon in the device browser tab
- Identify spools by FilaMan ID while keeping existing Bambu and OpenPrintTag external IDs
- Find and move existing spools without a plugin when the device has the required permissions
- Assign NTAG213/215/216 stickers with FilaScan Import 0.3.0+ and clear them on active or archived spools with 0.4.2+
- Create spools from the catalog or start sticker writes from FilaMan with FilaScan Import 0.4.0+
- Swipe up for device status, plugin guidance and update progress, and inspect spool photos, colors and details
- Try the touchscreen and virtual NFC stickers in the interactive browser demo

### Bug fixes

- Decode Bambu diameter, omit unreliable width and transmit OpenPrintTag measurements
- Retain tag opacity in spool details and catalog previews
- Keep the clear sticker action beside the location menu
- Restore demo and OTA publication for the new touchscreen navigation and animated device status
- Version browser assets to prevent stale navigation after beta updates
- Refresh cached UI assets when rebuilding the same firmware version
- Check printer status on connection and when opening device status
- Preserve queued changes across interruptions and bind them to the original registration
- Retry interrupted sticker writes and clears on the same sticker and verify the affected pages
- Boot the freshly installed firmware after a previous OTA update

### Performance

- Check the first 64 bytes for blank stickers and read compact spool references faster
- Cache catalog choices and load filaments for the selected material

## 0.3.0-beta.19 - 2026-12-27

### New features

- Move the swipe handle with device status and dismiss all submenus on swipe down

## 0.3.0-beta.18 - 2026-12-27

### Bug fixes

- Check printer status on connection and when opening device status

## 0.3.0-beta.17 - 2026-12-27

### New features

- Simplify device status with an animated control center and feature details
- Explain feature availability and label printer setup in device status

### Bug fixes

- Refresh cached UI assets when rebuilding the same firmware version

## 0.3.0-beta.16 - 2026-12-25

### New features

- Print spool labels manually or on live creation with Label Printer 0.4.0

### Bug fixes

- Version browser assets to prevent stale navigation after beta updates

## 0.3.0-beta.15 - 2026-12-24

### Bug fixes

- Restore demo and OTA publication for the new touchscreen navigation and animated device status

## 0.3.0-beta.14 - 2026-12-24

### New features

- Review uncertain filament matches before saving scanned spools
- Move back and close actions into a shared touchscreen header
- Animate device status and show the FilaScan Import 0.7.0 requirement for new imports

### Bug fixes

- Decode Bambu diameter, omit unreliable width and transmit OpenPrintTag measurements
- Retain tag opacity in spool details and catalog previews
- Keep the clear sticker action beside the location menu

## 0.3.0-beta.13 - 2026-12-21

### New features

- Display location inventory and clear location stickers with FilaScan Import 0.6.0

## 0.3.0-beta.12 - 2026-12-20

### New features

- Generate an interactive UI flowchart with Slint screenshots
- Write location stickers and scan them to move or import a spool

## 0.3.0-beta.11 - 2026-12-20

### New features

- Trigger printer auto-assignment on online scans with FilaScan Import 0.5.0+

## 0.3.0-beta.10 - 2026-12-20

- PN5180 and PN532 readers now make up to three attempts to write or clear an NFC sticker when communication is interrupted.
- Each retry checks the sticker UID, write protection and target pages. FilaScan skips matching data pages and stops if it detects another sticker or unexpected contents.

## 0.3.0-beta.9 - 2026-12-19

- Speed up NTAG scans on both PN5180 and PN532 readers. FilaScan checks the first 64 bytes for a blank sticker and can reject recognizable foreign records early.
- Recheck the target pages before writing or clearing and verify the written pages afterward. Data beyond the checked area can remain hidden on the sticker.

## 0.3.0-beta.8 - 2026-12-19

- PN5180 readers now retry failed NTAG scans while the sticker stays in place. The web console reports reception errors in plain language.
- Display FilaScan spool stickers after reading the complete spool record. Writing and clearing still require a full scan and readback.

## 0.3.0-beta.7 - 2026-12-19

- Clear a FilaScan sticker from an active or archived spool with FilaScan Import 0.4.2+. The scanner asks for the same sticker again if removed.
- Show archived spools clearly and return home with the back arrow. The browser demo now keeps the scanned spool visible after removal.
- Retry intermittent PN5180 sticker reads and report why writing is unavailable.
- Select the newly flashed firmware after a USB install even after an earlier OTA update.

## 0.3.0-beta.6 - 2026-12-18

- Create a spool from the FilaMan catalog and assign a blank NFC sticker on the scanner.
- Start a sticker write from FilaMan and confirm it on the device. Both new workflows require FilaScan Import 0.4.0.
- Cache manufacturer and material choices for two minutes, load matching filaments on demand and reset scrolling between selection steps.

## 0.3.0-beta.5 - 2026-12-18

- Fix PN5180 sticker writes that failed with “confirmed Type 2 tag is no longer
  present” even when the sticker stayed on the reader.
- Show filament details, remaining weight, temperatures and supported product
  images for verified FilaMan stickers. Existing stickers need no rewrite.
- Show filament and color in the spool picker when available. Cache details
  for up to 128 tagged spools for offline use.

## 0.3.0-beta.4 - 2026-12-13

- Show full-screen progress for firmware updates started on the device or
  from the web interface. Show 100% only after the write succeeds, followed
  by the restart countdown.
- Simulate successful and interrupted OTA updates in the desktop simulator.

## 0.3.0-beta.3 - 2026-12-13

- Fix quick swipes in spool details. Dragging from the last row now scrolls
  the table. Swipe up from the bottom handle to open device status.

## 0.3.0-beta.2 - 2026-12-12

- Choose Stable or Beta directly in the firmware update menu, also available in 0.2.11.
- Swipe up for device status, available FilaMan features and plugin guidance.
- Review larger spool photos, full-screen colors, technical details and
  revised location, archive and NFC dialogs.
- Keep the NFC write action visible while web configuration is active.
- Add a desktop simulator for comparing screens and testing scans and NFC writes.

## 0.3.0-beta.1 - 2026-12-11

- Find existing spools without a plugin and move them with FilaMan move
  permission. Select a location on screen or scan its assigned location tag.
- Read assigned FilaMan stickers. Factory tags and stickers now refer to the
  same FilaMan spool ID. Existing Bambu and OpenPrintTag external IDs stay valid.
- Write, verify and assign blank NTAG213/215/216 stickers to existing spools
  with FilaScan Import 0.3.0 or later. Resume interrupted writes on the same
  sticker and see whether a failed assignment was saved for retry.
- Tie offline operations to the original FilaMan registration and retain the
  previous queue file when saving changes to the SD card.

## 0.2.11 - 2026-12-12

- Switch between Stable and Beta on the firmware update screen. Changing
  the channel saves the selection and checks for updates without installing.

## 0.2.10 - 2026-12-11

- Choose the stable or beta firmware channel in the protected web interface.
- Show the selected channel and firmware version before installation.

## 0.2.9 - 2026-12-08

- Request 10 FilaMan spools per page by default to reduce the size of inventory
  and spool lookup responses.
- Allow 1–50 spools per request in the protected FilaMan web settings. Changing
  the value schedules a refresh at the next successful heartbeat.

## 0.2.8 - 2026-12-08

- Log HTTP framing, received bytes and how reading ended when a FilaMan API
  response fails. Keep the 50-spool pages so the failure can be reproduced.

## 0.2.7 - 2026-09-13

- Contact FilaMan as soon as Wi-Fi has an IP address; early scans wait for the
  initial connection check instead of immediately using the offline inventory.
- Retry pending offline synchronization while connected and serialize queue
  writes with synchronization. Release the busy state after SD write failures.
- Show a yellow outlined Offline badge beside the spool status while FilaMan
  is unavailable, and hide it when connected or integration is disabled.
- Publish the browser USB installer alongside the OTA channel, with optional
  internal flash erasure and settings-preserving installation by default.

## 0.2.6 - 2026-09-13

- Allow Enter to submit the web setup security code, with duplicate submissions
  blocked while unlocking.
- Suppress the inherited website icon in the configuration page.

## 0.2.5 - 2026-09-13

- Added an explicit, confirmed OTA installation action to the on-device
  firmware page when a newer release is available.

## 0.2.4 - 2026-09-13

- Separated the FilaMan offline inventory and queue state from network
  orchestration.
- Kept the FilaMan service busy until synchronized offline queue updates are
  persisted, preventing concurrent requests from overwriting newer queue state.
- Added repository-local Codex workflows for reproducible firmware builds,
  reset-free serial diagnostics and release validation.
- Unified local and GitHub Actions firmware packaging.

## 0.2.3 - 2026-09-13

- Added an SD-backed offline FilaMan mode. FilaScan keeps the active spool and
  regular-location inventory in RAM, writes the canonical snapshot only when it
  changes, and queues one desired storage location per spool while disconnected.
  Pending operations synchronize through the existing import and location
  endpoints after the FilaMan heartbeat recovers.
- Added FilaMan cache, connectivity and pending-operation status to the protected
  web interface.
- Fixed a nested framework borrow that caused a device panic when an OTA install
  started from the web interface.
- Added an on-device firmware page opened by swiping upward from the bottom
  edge. It shows the installed version and checks the GitHub OTA channel whenever
  the page is opened; installation remains in the protected web interface.
- Added user-initiated A/B OTA updates, GitHub Pages publication, boot
  confirmation and rollback support.

- Reduced PN5180 tag-removal confirmation to 750 ms and transient RF recovery
  to two seconds. Payload reads now stop after two consecutive attempts without
  additional blocks while retaining the five-attempt maximum.
- Added a boot-only Wi-Fi fallback that starts the setup access point after 60
  seconds without a connection or IPv4 address while retaining stored
  credentials. Later connection losses do not activate the fallback.
- Added the official FilaMan device heartbeat with local IPv4 reporting so
  FilaMan can display the registered device's online state and address.
- Added the ESP32 reset reason to the startup diagnostic log for passive crash
  diagnosis without a persistent USB or browser connection.
- Added one-time FilaMan device-code registration to the protected web
  interface. FilaScan exchanges the six-character code for a permanent device
  token, validates it and stores it on the SD card without logging the code or
  token. The stored token is never returned to the browser; the UI exposes only
  registration status, non-secret device identity and local logout.
- Serialized background log, catalog and FilaMan status polling in the web
  interface so browser keep-alive requests do not exhaust the device's two HTTP
  workers while the protected configuration is being unlocked.
- Added separate PN532 and PN5180 reader backends behind a common event
  interface.
- Added automatic reader detection with PN5180 version validation and PN532
  fallback.
- Added PN5180 ISO/IEC 14443-A activation, hardware MIFARE Classic
  authentication and Bambu payload reading.
- Added PN5180 receive-status validation, tag-removal debouncing and targeted
  hardware recovery for BUSY, SPI and pin failures.
- Kept completed PN5180 scans latched until the RFID field has been continuously
  empty, preventing repeated reads of a stationary spool and alternation between
  its two tags.
- Added build-time reader overrides through `FILASCAN_RFID_READER`.

## 0.2.0 - 2026-08-12

- Added English and German device and configuration interfaces with persistent
  language selection.
- Added validated BambuStudio catalog downloads, localized official color
  names, daily updates and an SD-card catalog cache.
- Added Bambu EU Store product-image resolution without a bundled static map.
- Added validated 240-pixel JPEG downloads and a persistent SD-card image cache.
- Added configurable FilaMan plugin integration using the Bambu Tray UID as the
  external spool identifier.
- Added user-confirmed location selection for new spools while excluding Bambu
  AMS locations.
- Added location changes and confirmed archival for registered FilaMan spools.
- Added configurable HTTP or certificate-validated HTTPS connections to
  FilaMan.
- Expanded the live diagnostic console with decoded tag fields and raw payload
  blocks while keeping authentication keys and credentials out of the log.
- Improved PN532 retry and target-reacquisition behavior for intermittent RFID
  reads.
- Added tag-driven GitHub releases for the merged ESP32-S3 image, checksum and
  build metadata.

## 0.1.0

- Replaced the SpoolEase application layer with a standalone Bambu RFID reader.
- Added direct display of material, official color mapping and spool parameters.
- Added a large on-device color preview with two-color tag support.
- Limited the web interface to Wi-Fi provisioning.
- Added a continuously updated web diagnostic log for RFID reads and retries.
- Separated unsupported tag types from transient authentication/read failures.
- Added PN532 passive-target reacquisition and partial-read reuse for weakly
  coupled tags.
- Removed inventory, printer/AMS MQTT, scale, tag-writing, print-analysis and
  Spoolman bridge code.
- Renamed the firmware package and build output to FilaScan.
