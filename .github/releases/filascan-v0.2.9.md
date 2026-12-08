# FilaScan 0.2.9

FilaScan now requests 10 spools per page from FilaMan by default, down from 50.
Smaller responses help inventories that exceeded the firmware's 256 KiB
per-response limit. This also lets affected users test whether smaller requests
avoid premature HTTP connection closures.

- **FilaMan integration → Spools per request** in the protected web interface
  accepts 1–50. The default applies automatically to existing installations.
- Inventory refresh and online spool lookup use the same setting and keep
  paging through the inventory as needed. Changing the setting schedules an
  inventory refresh for the next successful heartbeat.
- The HTTP diagnostics introduced in 0.2.8 are available if a request still fails.

## Installation

Check for updates and install from the firmware page on the device or in the
protected web interface. For USB installation or recovery, use the
[FilaScan web installer](https://masonvx.github.io/FilaScan/). Leave **Erase
device** unchecked to preserve compatible FilaScan settings.
