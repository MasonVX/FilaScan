# FilaScan 0.3.0 Beta 5

The PN5180 reader now reselects the same sticker in a fresh RF field before
writing and before checking the result. This fixes the “confirmed Type 2 tag
is no longer present” error seen with stationary stickers. The web console
reports reading, verification and FilaMan assignment separately.

Scan an assigned sticker to see the filament, color, remaining weight, print
and drying temperatures, and a supported product image when available.
FilaScan checks the spool ID and chip UID before displaying FilaMan data.
The offline inventory caches details for up to 128 tagged spools.

**Existing stickers work without rewriting.** Reading assigned stickers works
in basic mode. Writing and assigning new ones requires FilaScan Import 0.3.0
or later and a connection to FilaMan.

To update from Beta 4, swipe up, open **Updates**, select **Beta**, check
for updates and confirm **0.3.0-beta.5**. Keep the device powered on until
it restarts.
