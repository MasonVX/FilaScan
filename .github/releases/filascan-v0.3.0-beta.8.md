# FilaScan 0.3.0 Beta 8

If a PN5180 reader misses an NTAG sticker, leave it in place. FilaScan now retries
automatically, including when the first chip identification fails. The web
console distinguishes CRC or parity errors, protocol errors and collisions.

For FilaScan spool stickers, the scanner can display the spool as soon as it
has read the complete record. Writing and clearing still require a full scan,
confirmation and verification by reading the sticker back.

The change worked on one scanner. Testing on the scanner that reported the
intermittent failures is still pending.

Swipe up, open **Updates**, select **Beta** and confirm **0.3.0-beta.8**.
Keep the device powered until it restarts.
