"""GPU capture for the disposable six-fork board cycle."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import time

from playwright.sync_api import sync_playwright


def bind_board(folder):
    """Bind the purchased mill to the isolated board before the live server boots."""
    original = folder / "workshops/pilot.toml"
    text = original.read_text()
    before, state = text.split("[items.item_4.state]")
    assert 'machine_id = "fork_pilot"' in before and before.count("board_ids = []") == 1
    before = before.replace('workshop_id = "pilot"', 'workshop_id = "default"')
    before = before.replace("board_ids = []", 'board_ids = ["board0"]')
    with (folder / "workshops/default.toml").open("x") as target:
        target.write(before + "[items.item_4.state]" + state)
    original.rename(folder / "before-film.toml")


@contextmanager
def record(folder, port, camera):
    scope = Path("/sys/fs/cgroup" + Path("/proc/self/cgroup").read_text().strip().split(":")[-1])
    quota = (scope / "cpu.max").read_text().strip()
    assert quota == "50000 100000" and os.sched_getaffinity(0) == {0, 1, 2, 6, 7, 8}
    errors = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv("GOLDEN_CHROMIUM", pw.chromium.executable_path), args=[
            "--use-gl=angle", "--use-angle=vulkan", "--enable-features=Vulkan", "--ozone-platform=headless",
        ])
        size = dict(width=1280, height=800)
        context = browser.new_context(viewport=size, record_video_dir=folder, record_video_size=size)
        page = context.new_page()
        # Sync Playwright delivers callbacks in batches while the host sends
        # board commands. Measure browser cadence on the page's own clock.
        page.add_init_script("""(() => {
            const timing = window.forkTiming = { frames_ms: [], responses_ms: [], stages: [] };
            window.addEventListener('webglcontextlost', event => {
                console.error('Workshop graphics context lost', event.statusMessage);
            }, true);
            const frame = time => {
                timing.frames_ms.push(time);
                requestAnimationFrame(frame);
            };
            requestAnimationFrame(frame);
            new PerformanceObserver(list => {
                for (const resource of list.getEntries()) {
                    if (resource.name.endsWith('/sessions/live_fork_pilot/state'))
                        timing.responses_ms.push(resource.responseEnd);
                }
            }).observe({type: 'resource', buffered: true});
        })()""")
        readings = []
        page.on("response", lambda r: readings.append(time.monotonic())
                if r.url.endswith("/sessions/live_fork_pilot/state") and r.ok else None)
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("response", lambda r: errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
        page.on("console", lambda m: errors.append(m.text[:500]) if m.type == "error" else None)
        started = time.monotonic()
        try:
            page.goto(f"http://127.0.0.1:{port}/workshop", timeout=90000, wait_until="domcontentloaded")
            # A cold workshop may still be loading the purchased machine
            # when the canvas first appears. Wait for live board readings.
            page.wait_for_function("window.forkTiming.responses_ms.length >= 2", timeout=120000)
            page.wait_for_timeout(5000)
            gpu = page.get_by_test_id("workshop-canvas").evaluate("""canvas => {
                const gl = canvas.getContext('webgl2');
                if (!gl || gl.isContextLost()) throw new Error('Workshop graphics unavailable');
                return gl.getParameter(gl.getExtension('WEBGL_debug_renderer_info').UNMASKED_RENDERER_WEBGL);
            }""")
            assert not any(name in gpu.lower() for name in ("swiftshader", "llvmpipe", "lavapipe")), gpu
            print(json.dumps(dict(type="progress", gpu=gpu, quota=quota, scope=scope.name)), flush=True)
            page.mouse.click(610, 453)
            page.wait_for_timeout(5000)
            auto = page.get_by_test_id("machine-view-auto")
            if auto.get_attribute("aria-pressed") == "true":
                auto.click()
            if camera != "front":
                # Machine View orbits 0.008 radians per pixel. Look into the fork mouths.
                dx, dy = {"side": (142, -42), "spindle": (335, -45), "rear": (393, -54), "overhead": (0, 144)}[camera]
                page.mouse.move(350, 380)
                page.mouse.down()
                page.mouse.move(350 + dx, 380 + dy, steps=12)
                page.mouse.up()
            page.mouse.move(544, 448)
            page.mouse.wheel(0, -235)
            if camera == "side":
                page.wait_for_timeout(1000)
                page.mouse.wheel(0, -235)
            page.wait_for_timeout(4000)
            assert auto.get_attribute("aria-pressed") == "false"
            page.mouse.move(90, 730)
            page.screenshot(path=folder / "view.png", timeout=60000)
            assert len(readings) >= 2, "Machine View did not read the live board session"
            assert not errors, errors[:3]
            yield page
            timing = page.evaluate("window.forkTiming")
            assert timing["frames_ms"] and timing["responses_ms"], "missing browser timing"
            (folder / "timing.json").write_text(json.dumps(timing))
            if camera == "spindle":
                stages = timing["stages"]
                assert [stage["label"] for stage in stages[:2]] == ["start", "selected"]
                lost = [stage for stage in stages[2:] if stage.get("following") != "true"]
                assert stages[2:] and not lost, lost
        finally:
            page.close()
            context.close()
            browser.close()
            (folder / "browser.json").write_text(json.dumps(dict(errors=errors, quota=quota, camera=camera,
                scope=scope.name, elapsed_s=time.monotonic() - started, reads_s=[t-started for t in readings])))
    assert not errors, errors[:3]
