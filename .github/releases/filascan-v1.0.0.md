# FilaScan 1.0.0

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

Swipe up, open **Updates**, select **Stable** and confirm **1.0.0**.
Keep the device powered until it restarts.
