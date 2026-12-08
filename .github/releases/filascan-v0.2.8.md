# FilaScan 0.2.8

This release helps investigate truncated FilaMan inventory
responses. It keeps the 50-spool page size and adds a warning with the request
path, HTTP status, Content-Length, Transfer-Encoding, received body bytes and
how reading ended. The warning excludes credentials and response bodies.

## Install and reproduce

Check for updates and install from the firmware page on the device or in the
protected web interface. For USB installation or recovery, use the
[FilaScan web installer](https://masonvx.github.io/FilaScan/).
Leave **Erase device** unchecked to preserve compatible FilaScan settings.

After boot, wait for the inventory refresh or scan a spool and retry saving its
location. Share the `FilaMan HTTP` or `FilaMan HTTPS` warning and the following
error from the protected web interface’s diagnostics log.
