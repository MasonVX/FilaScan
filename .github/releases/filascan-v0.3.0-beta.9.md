# FilaScan 0.3.0 Beta 9

PN5180 and PN532 readers now need fewer NFC exchanges when writing or
clearing a FilaScan sticker. On an NTAG216 with 872 bytes of user memory,
checking for a blank sticker takes four user-memory reads instead of 55.

FilaScan still checks the UID, write protection and all target pages before
writing. Keep the sticker in place until the scanner verifies the written
pages. Existing FilaScan stickers need no rewrite.

**Use a dedicated sticker.** The blank check covers the first 64 bytes of user
memory. Older data farther back may remain on the chip and become hidden from
other NFC apps. Clearing removes the FilaScan reference only.

Swipe up, open **Updates**, select **Beta** and confirm **0.3.0-beta.9**.
Keep the device powered until it restarts.
