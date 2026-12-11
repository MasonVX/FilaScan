# FilaScan 0.3.0 Beta 1

FilaScan uses the FilaMan spool ID as the common identity for Bambu,
OpenPrintTag and additional FilaMan NFC stickers. Existing external IDs
still identify the original spools.

- Use the NFC write dialog to write and assign a blank, writable NTAG213,
  NTAG215 or NTAG216 to an existing spool through FilaScan Import.
- Find and move existing spools without the plugin. Native location changes
  require the device permission `spool_events:create_move_location`.
- Restore scoped offline operations from the latest valid SD queue file.

On FilaScan 0.2.10, choose **Beta** under **Firmware update** in the protected
web interface, check for updates, and confirm version `0.3.0-beta.1`. Switch
back to **Stable** to receive the next newer stable firmware.
