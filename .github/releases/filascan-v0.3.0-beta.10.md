# FilaScan 0.3.0 Beta 10

**Keep the sticker on the reader** while writing or clearing it. Both PN5180
and PN532 readers now make up to three attempts if communication fails.

Before each retry, FilaScan checks the sticker UID, write protection and
target pages. It skips data pages that already match. If it detects a different
sticker or unexpected data, it stops. If prompted, leave the dialog open
and place the same sticker back on the reader.

Swipe up, open **Updates**, select **Beta** and confirm **0.3.0-beta.10**.
Keep the device powered until it restarts.
