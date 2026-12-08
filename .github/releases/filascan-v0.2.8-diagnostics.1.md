# FilaScan 0.2.8-diagnostics.1

This diagnostic pre-release helps investigate truncated FilaMan inventory
responses. It keeps the 50-spool page size and adds a warning with the request
path, HTTP status, Content-Length, Transfer-Encoding, received body bytes and
how reading ended. The warning excludes credentials and response bodies.

## Install and reproduce

Install over USB. This build is outside the public web installer and OTA channel.
For an existing FilaScan installation with the current 16 MB partition layout,
write the application-only `FilaScan-0.2.8-diagnostics.1-ota.bin` image at
`0x200000` and clear the OTA selection region (`0x9000`, length `0x2000`) to boot
that slot. Keep other flash regions and the SD card intact. For a fresh install
or USB recovery, use the merged `FilaScan-esp32s3.bin` image.

After boot, wait for the inventory refresh or scan a spool and retry saving its
location. Share the `FilaMan HTTP` or `FilaMan HTTPS` warning and the following
error from the protected web interface’s diagnostics log.
