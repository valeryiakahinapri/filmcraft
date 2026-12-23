#!/usr/bin/env python3
"""The FilmCraft browser gate (PLAN.md §5.I): run against a deployed preview.

Serves as the standing end-to-end check of the web build between rounds. It drives a real
Chromium through the page API (`window.filmcraft`, docs/control-protocol.md) and asserts:

  1. boot          the wasm app settles and answers `ui.inspect`
  2. viewport×mode for every viewport in the matrix and every screen mode, every registered
                  panel rect is non-inverted and inside the window
  3. layout        `exportLayout` → `applyLayout` → `exportLayout` deep-equals (round-trip)
  4. playback      5 s of playback: frames shown, the fps meter alive, no hard error

Scrub-latency p95 and the audio-underrun counter stay unprobed here: they live in the web
audio/perf modules and are not yet page-visible; asserting them needs product work first.

Usage:
  gate-browser.py [--url http://localhost:3000/] [--executable PATH] [--viewports WxH,...]
                  [--modes edit,import,export] [--keep-open]

`--executable` points at any Chromium (Playwright's bundled one is used when omitted);
agent-browser's Chrome works too: `--executable ~/.agent-browser/browsers/chrome-*/chrome`.
Exit code 0 = gate green; nonzero = failures (also printed).
"""
import argparse
import json
import sys
import time

from playwright.sync_api import sync_playwright

VIEWPORTS = ["1920x1080", "1440x900", "1280x800", "1024x640", "900x560"]
MODES = ["edit", "import", "export"]


def call(page, method, params="{}"):
    """A control request through the page API: resolves with the method's result, throws on error."""
    return page.evaluate(f"() => window.filmcraft.request({method!r}, {params})")


def boot(page, url):
    page.goto(url, wait_until="commit", timeout=60_000)
    deadline = time.time() + 120
    while time.time() < deadline:
        try:
            if page.evaluate("() => !!(window.filmcraftLoad && window.filmcraftLoad.readyMs)"):
                break
        except Exception:
            pass
        page.wait_for_timeout(500)
    else:
        raise RuntimeError(f"app never booted at {url}")
    try:
        return call(page, "ui.inspect")
    except Exception as error:
        raise RuntimeError(f"ui.inspect failed after boot: {error}")


def rects_valid(elements, window):
    """Every element rect: not inverted, inside the window (1pt grace for strokes)."""
    problems = []
    for element in elements:
        identifier = element.get("id", "?")
        rect = element.get("rect")
        if not rect or len(rect) != 4:
            problems.append(f"{identifier}: no rect")
            continue
        x, y, w, h = rect
        if not all(isinstance(v, (int, float)) for v in rect):
            problems.append(f"{identifier}: non-numeric rect {rect}")
            continue
        if w <= 0 or h <= 0:
            problems.append(f"{identifier}: inverted rect {rect}")
        if x < -1 or y < -1 or x + w > window[0] + 1 or y + h > window[1] + 1:
            problems.append(f"{identifier}: rect {rect} outside window {window}")
    return problems


def probe_viewport(page, mode, width, height):
    page.set_viewport_size({"width": width, "height": height})
    try:
        call(page, "ui.set", f"{{'mode': '{mode}'}}")
    except Exception as error:
        return [f"ui.set mode {mode} failed: {error}"]
    page.wait_for_timeout(600)
    try:
        result = call(page, "ui.elements", "{'prefix': 'panel.'}")
    except Exception as error:
        return [f"ui.elements failed in mode {mode}: {error}"]
    info = call(page, "ui.inspect")
    window = (info["window"][0], info["window"][1])
    return rects_valid(result, window)


def probe_layout_roundtrip(page):
    try:
        exported = page.evaluate("() => window.filmcraft.exportLayout()")
        applied = page.evaluate("(layout) => window.filmcraft.applyLayout(layout, {})", exported)
        again = page.evaluate("() => window.filmcraft.exportLayout()")
    except Exception as error:
        return [f"layout round-trip threw: {error}"]
    if again == exported:
        return []
    first, second = json.dumps(exported, sort_keys=True), json.dumps(again, sort_keys=True)
    return [f"layout round-trip differs: {first[:120]}… vs {second[:120]}…"]


def probe_playback(page):
    try:
        reply = call(page, "ui.playback", "{'action': 'play'}")
    except Exception as error:
        return [f"playback did not start: {error}"]
    if not reply or not reply.get("playing"):
        return [f"playback did not start: {reply}"]
    page.wait_for_timeout(5_000)
    info = call(page, "ui.inspect")
    call(page, "ui.playback", "{'action': 'stop'}")
    problems = []
    shown, dropped = info["playback"]["shown"], info["playback"]["dropped"]
    if shown <= 0:
        problems.append(f"no frames shown in 5s of playback (shown={shown}, dropped={dropped})")
    if info.get("fps", 0) < 1:
        problems.append(f"fps meter reads {info.get('fps')} during playback")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://localhost:3000/filmcraft/index.html")
    parser.add_argument("--executable", default=None)
    parser.add_argument("--viewports", default=",".join(VIEWPORTS))
    parser.add_argument("--modes", default=",".join(MODES))
    parser.add_argument("--keep-open", action="store_true")
    args = parser.parse_args()

    viewports = [tuple(int(v) for v in vp.split("x")) for vp in args.viewports.split(",")]
    modes = args.modes.split(",")

    failures = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(
            executable_path=args.executable,
            args=["--enable-unsafe-webgpu", "--use-gl=angle", "--use-angle=swiftshader"],
        )
        page = browser.new_page(viewport={"width": 1440, "height": 900})
        try:
            info = boot(page, args.url)
            print(f"boot ok: window {info['window']}, {info['elements']} elements")
        except Exception as error:
            print(f"FAIL boot: {error}")
            browser.close()
            sys.exit(1)

        for width, height in viewports:
            for mode in modes:
                problems = probe_viewport(page, mode, width, height)
                label = f"{width}x{height}/{mode}"
                if problems:
                    failures += [f"{label}: {p}" for p in problems]
                    print(f"FAIL {label}: {len(problems)} rect problems")
                else:
                    print(f"ok   {label}")

        page.set_viewport_size({"width": 1440, "height": 900})
        try:
            call(page, "ui.set", "{'mode': 'edit'}")
        except Exception as error:
            failures.append(f"layout: ui.set mode edit failed: {error}")
        page.wait_for_timeout(400)
        for problem in probe_layout_roundtrip(page):
            failures.append(f"layout: {problem}")
        print("ok   layout round-trip" if not any(f.startswith("layout:") for f in failures) else "FAIL layout round-trip")

        for problem in probe_playback(page):
            failures.append(f"playback: {problem}")
        print("ok   playback 5s" if not any(f.startswith("playback:") for f in failures) else "FAIL playback")

        browser.close()

    if failures:
        print(f"\n{len(failures)} gate failure(s):")
        for failure in failures:
            print(f"  - {failure}")
        sys.exit(1)
    print("\ngate green")


if __name__ == "__main__":
    main()
