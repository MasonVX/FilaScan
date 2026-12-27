"""Run against the static demo directory with Chrome installed.

uv run --with playwright python scripts/test-simulator-wasm.py http://127.0.0.1:8789/
"""
import sys
from pathlib import Path
import re

from playwright.sync_api import expect, sync_playwright


def smoke(context, url, dev):
    page = context.new_page()
    errors = []
    requested = set()
    page.on("request", lambda r: requested.add(r.url))
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda r: errors.append(r.url) if r.method != "GET" else None)
    page.goto(url + ("?mode=dev" if dev else ""))
    canvas = page.locator("canvas#screen")
    expect(canvas).to_be_visible()
    expect(page.locator("h1")).to_have_text("Spool Scanner")
    expect(page).to_have_title(re.compile(r"^Spool Scanner"))
    expect(page.locator("#reset")).to_be_enabled(timeout=15000)
    expect(page.locator("#fault")).to_be_visible(visible=dev)
    expect(page.locator("#update-failure")).to_be_visible(visible=dev)

    def place(tag):
        if dev:
            page.select_option("#tag", tag)
            expect(page.locator("#tag")).to_have_value(tag)
        elif tag == "none":
            page.click("#sensor")
            expect(page.locator("#sensor")).to_be_disabled()
        else:
            button = page.locator(f'[data-tag="{tag}"]')
            button.click()
            expect(button).to_have_attribute("aria-pressed", "true")

    def frame():
        assert not errors, errors
        assert not page.locator("#status.error").count(), page.inner_text("#status")
        return canvas.evaluate("c => c.toDataURL()")

    if not dev:
        version = re.search(r'^version = "([^"]+)"', (Path(__file__).resolve().parents[1] / "core/Cargo.toml").read_text(), re.M)[1]
        expect(page.locator("#demo-name")).to_contain_text(version)
        keys = {request.split("?v=")[1] for request in requested if "?v=" in request}
        assert len(keys) == 1, f"Mixed demo builds: {keys}"
        asset_version = keys.pop()
        assert re.fullmatch(re.escape(version) + r"-[0-9a-f]{12}", asset_version)
        for asset in ("display.js", "demo.js", "demo.css", "wasm.js", "pkg/filascan.js", "pkg/filascan_bg.wasm"):
            assert f"{url}{asset}?v={asset_version}" in requested, f"Missing versioned demo asset: {asset}"
        expect(page.locator("html")).to_have_attribute("lang", "en")
        expect(page.locator("#language")).to_have_value("en")
        expect(page.locator("#status")).to_have_text("Place a spool or NFC tag on the reader")
        english = frame()
        page.select_option("#language", "de")
        expect(page.locator("html")).to_have_attribute("lang", "de")
        assert frame() != english, "Language change did not update the display"

    initial = frame()
    images = {initial}
    for tag in ("bambu", "prusament", "ntag"):
        place(tag)
        images.add(frame())
    assert len(images) == 4, "Expected distinct frames for idle and each virtual tag"
    page.click("#reset")
    if dev:
        expect(page.locator("#tag")).to_have_value("none")
    else:
        expect(page.locator("#sensor")).to_be_disabled()
    assert frame() == initial, "Reset did not restore the idle display"

    canvas.scroll_into_view_if_needed()
    box = canvas.bounding_box()
    def tap(x, y):
        page.mouse.click(box["x"] + box["width"] * x / 480,
                         box["y"] + box["height"] * y / 320)

    for tag in ("bambu", "prusament"):
        place(tag)
        spool = frame()
        assert spool != initial
        if not dev and tag == "bambu":
            page.click('[data-tag="bambu"]')
            expect(page.locator("#sensor")).to_be_disabled()
        else:
            place("none")
        assert frame() == spool, f"Removing {tag} dismissed the spool"
        tap(452, 28)
        assert frame() == initial, f"Header X did not close {tag}"

    place("bambu")
    tap(440, 262)
    tap(350, 69)  # Print label
    tap(140, 180)  # One-time template
    tap(220, 282)
    expect(page.locator("#status")).to_contain_text("#42 · Gesendet")
    tap(450, 28)
    page.click("#reset")

    place("location")
    expect(page.locator("#status")).to_contain_text("zuerst")
    location_view = frame()
    place("none")
    assert frame() == location_view and location_view != initial
    tap(440, 262)
    tap(210, 263)  # Clear sticker beside the menu
    expect(page.locator("#status")).to_contain_text("denselben Sticker")
    place("location")
    expect(page.locator("#status")).to_contain_text("Lagerort und Spulen")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("Sticker geleert")
    page.click("#reset")
    place("bambu")
    place("none")
    place("location")
    expect(page.locator("#status")).to_contain_text("Trockenbox 1")
    place("none")
    place("location")
    expect(page.locator("#status")).to_contain_text("zuerst")
    page.click("#reset")

    tap(220, 235)
    tap(240, 175)  # Location sticker
    tap(200, 211)  # Trockenbox 2
    place("ntag")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("Lagerort-Sticker verifiziert")
    tap(240, 285)
    place("bambu")
    place("ntag")
    expect(page.locator("#status")).to_contain_text("Trockenbox 2")
    page.click("#reset")

    if dev:
        page.select_option("#mode", "sticker")
        expect(page.locator("#webwrite")).to_be_disabled()
        page.select_option("#mode", "online")
        page.click("#webwrite")
        expect(page.locator("#status")).to_contain_text("Webauftrag")
        place("ntag")
        expect(page.locator("#write-pill")).to_contain_text("Kein vollständiger")
        tap(310, 283)
        expect(page.locator("#write-pill")).to_contain_text("#42")
        page.click("#reset")

    tap(220, 285)  # New spool
    for _ in range(3):
        tap(100, 96)  # Prusament > PLA > Galaxy Black
    tap(380, 285)  # Next
    place("ntag")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("Spule angelegt und Sticker zugeordnet")
    tap(350, 285)
    expect(page.locator("#status")).to_contain_text("#100")
    page.click("#reset")

    tap(220, 235)  # Write sticker
    tap(240, 105)  # Spool sticker
    tap(235, 170)  # Prusament #73
    place("ntag")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("Sticker verifiziert und zugeordnet")
    tap(350, 285)  # Close the write dialog before scanning again
    place("none")
    place("ntag")
    expect(page.locator("#status")).to_contain_text("#73")
    # Details must follow the pointer before release, including a fast drag.
    tap(440, 262)
    tap(340, 70)
    x = box["x"] + box["width"] / 2
    def drag_to(y):
        page.mouse.move(x, box["y"] + box["height"] * y / 320)
        page.evaluate("() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))")

    drag_to(240)
    page.mouse.down()
    frames = set()
    for y in (210, 180, 150, 120, 90):
        drag_to(y)
        frames.add(frame())
    page.mouse.up()
    assert len(frames) >= 3, "Details did not scroll during drag"
    tap(452, 28)
    tap(440, 262)
    tap(340, 70)
    before = frame()
    drag_to(175)
    page.mouse.wheel(0, 100)
    page.wait_for_function("old => document.querySelector('#screen').toDataURL() !== old",
                           arg=before, timeout=2500)
    tap(452, 28)
    place("none")
    tap(440, 262)
    tap(340, 163)  # Clear remains available after removal
    expect(page.locator("#status")).to_contain_text("denselben Sticker")
    place("ntag")
    expect(page.locator("#status")).to_contain_text("Zuordnung in FilaMan lösen")
    place("none")
    expect(page.locator("#status")).to_contain_text("denselben Sticker")
    place("ntag")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("geleert und freigegeben")
    tap(240, 285)
    expect(page.locator("#status")).to_contain_text("Leerer NFC-Sticker")
    place("none")
    tap(220, 235)
    tap(240, 105)  # Spool sticker
    tap(240, 123)
    place("ntag")
    tap(310, 283)
    expect(page.locator("#status")).to_contain_text("Sticker verifiziert und zugeordnet")
    tap(340, 285)
    expect(page.locator("#status")).to_contain_text("#42")
    tap(452, 28)
    expect(page.locator("#status")).to_contain_text("Spule oder NFC-Tag auflegen")
    page.click("#reset")
    x = box["x"] + box["width"] / 2
    page.mouse.move(x, box["y"] + box["height"] * 0.98)
    page.mouse.down()
    page.mouse.move(x, box["y"] + box["height"] / 2, steps=5)
    page.mouse.up()
    # The first frame still shows the underlying page as the status sheet starts moving.
    page.wait_for_function("old => document.querySelector('#screen').toDataURL() !== old",
                           arg=initial, timeout=2500)
    assert frame() != initial, "Swipe up did not change the display"
    # Wait for the vertical sheet and the animated submenus to settle.
    page.wait_for_timeout(320)
    center = frame()
    tap(200, 140)
    page.wait_for_timeout(300)
    features = frame()
    assert features != center
    tap(350, 68)
    assert frame() != features, "Connection tab did not open"
    tap(90, 68)
    assert frame() == features
    tap(180, 303)
    page.wait_for_timeout(300)
    detail = frame()
    assert detail != features
    tap(200, 285)
    page.wait_for_timeout(300)
    assert frame() != detail, "Printer settings did not open"
    tap(24, 24)
    page.wait_for_timeout(300)
    assert frame() == detail, "Back should return to print help"
    page.mouse.move(x, box["y"] + box["height"] * 0.015)
    page.mouse.down()
    page.mouse.move(x, box["y"] + box["height"] / 2, steps=5)
    page.mouse.up()
    page.wait_for_timeout(300)
    assert frame() == initial, "Swipe down from print help should dismiss the entire sheet"
    print("PASS", page.url)
    return page


if __name__ == "__main__":
    with sync_playwright() as playwright:
        chrome = playwright.chromium.launch(channel="chrome")
        context = chrome.new_context(locale="de-DE")
        url = sys.argv[1].rstrip("/") + "/"
        demo = smoke(context, url, False)
        demo.click("#reset")
        demo.set_viewport_size({"width": 375, "height": 812})
        expect(demo.locator("#demo-name:visible, .demo-channels [aria-current]")).to_be_visible()
        rows = demo.locator("[data-tag]").evaluate_all("items => items.map(i => i.offsetTop)")
        assert len(rows) == 4 and len(set(rows)) == 1, "Mobile samples must share one row"
        brand = demo.locator(".plate strong")
        expect(brand).to_have_text("Spool Scanner")
        assert brand.bounding_box()["x"] + brand.bounding_box()["width"] < demo.locator("#sensor").bounding_box()["x"]
        demo.click('[data-tag="bambu"]')
        smoke(context, url, True)
        expect(demo.locator('[data-tag="bambu"]')).to_have_attribute("aria-pressed", "true")
        expect(demo.locator("#sensor span")).to_have_count(1)
        print("PASS independent tabs")
        chrome.close()
