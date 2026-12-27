---
name: filascan-ui
description: Change or verify the FilaScan touchscreen UI, spool details, NFC dialogs, device status, or web configuration using the Slint simulator and focused checks.
---

# FilaScan UI

Work from the FilaScan repository root.

## Find the relevant surface

- In `core/ui/`, edit the relevant screen in `home.slint`, `status.slint`,
  `spool.slint`, `location.slint`, `nfc.slint` or `update.slint`.
  Navigation lives in `appwindow.slint`, shared styles and controls in
  `components.slint`, and state and callbacks in `app.slint`.
- Keep the screens together in the shared UI checkout (`feature/ui-review`).
  Use `./scripts/run-simulator.sh` on port 8788 for current development.
  When a comparison is useful, run `./scripts/run-simulator.sh --reference`
  on 8787 and `python3 scripts/compare-simulator.py` on 8790 from that same
  checkout. Reuse running services if they already show the intended builds.
- Spool details share `core/src/app/spool_view.rs` between firmware and
  simulator. NFC dialog behavior lives in `core/src/app/nfc.rs`.
- The simulator renders these Slint files and supplies sample data and
  events. `simulator/index.html` controls the simulation. The device's
  protected web configuration is in `core/static/`.
- Keep reader readiness, FilaMan connection, feature availability, and the
  latest action result distinct. Show a cause only when the device knows it.
  Distinguish live inventory, cached data, and changes saved for retry.

## Verify the change

- Run `./scripts/test-simulator.sh` for tag formats and Slint behavior. Start
  with the failing test or affected source when a check fails.
- Check behavior with targeted simulator assertions. For layout changes,
  inspect only the changed screen at 480 × 320, usually with one or two
  screenshots. Check both languages when labels change. Skip unrelated
  screens and product photos. Use additional images only to diagnose or
  verify a specific issue.
  For simulator controls see [the simulator guide](../../../docs/simulator.md).
- Slint's embedded font collects glyphs from its source. If text supplied
  by Rust introduces new symbols, check that they render in the simulator.
- During UI review, use the simulator and defer firmware builds and flashing
  until review is complete or the user requests hardware work. Use
  `filascan-device` for firmware compilation or testing on the board.
  The simulator covers UI behavior and virtual tag data.
  RF behavior and physical writes require the reader.
