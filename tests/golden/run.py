#!/usr/bin/env python3
"""Runs the workshop golden scenarios (plan 20.9) in headless Chromium against real firmware.

Each scenario gets a private bench server and UI dev server on free ports with an empty data folder under --out,
and both are stopped afterwards. Output is JSON Lines. Exit code 1 means a scenario failed.
"""
import argparse
import importlib
import json
import os
import random
import signal
import socket
import subprocess
import sys
import time
import traceback
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

from workshop import Workshop, emit

ROOT = Path(__file__).resolve().parents[2]
# The workshop loads the staged smoothie-control app from /control/; a server started outside the repository root needs the folder named.
if (ROOT / "third_party/smoothie-control-dist").is_dir():
    os.environ.setdefault("BENCH_CONTROL_DIR", str(ROOT / "third_party/smoothie-control-dist"))
GPU_GL_ARGS = "--use-gl=angle --use-angle=vulkan --enable-features=Vulkan --ozone-platform=headless"


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def free_board_base(count: int = 16) -> int:
    """A run of free ports below the ephemeral range: boards must get the same ports back after a server
    restart, and any program's outgoing connection could otherwise take one in between."""
    for _ in range(200):
        base = random.randrange(20000, 30000, count)
        sockets = []
        try:
            for port in range(base, base + count):
                sockets.append(socket.socket())
                sockets[-1].bind(("127.0.0.1", port))
            return base
        except OSError:
            continue
        finally:
            for held in sockets:
                held.close()
    raise RuntimeError("no free port run for the boards")


def wait_for(url: str, process: subprocess.Popen) -> None:
    for _ in range(180):
        if process.poll() is not None:
            raise RuntimeError(f"{process.args[0]} exited with {process.returncode}")
        try:
            urllib.request.urlopen(url, timeout=2)
            return
        except OSError:
            time.sleep(1)
    raise RuntimeError(f"no answer from {url}")


def run_scenario(name: str, options: argparse.Namespace) -> bool:
    folder = options.out / f"{name}-{os.getpid()}"
    (folder / "data").mkdir(parents=True)
    api_port, ui_port, board_base = free_port(), free_port(), free_board_base()
    ui_url = f"http://localhost:{ui_port}"
    api_url = f"http://127.0.0.1:{api_port}/api/v1"
    started = []

    def start(command, log, **extra):
        with open(folder / log, "wb") as sink:
            started.append(subprocess.Popen(command, stdout=sink, stderr=subprocess.STDOUT, start_new_session=True, **extra))
        return started[-1]

    try:
        command = [str(options.bench), "--port", str(api_port), "--data-dir", str(folder / "data"), "--dev-origin", ui_url,
                   "--render", getattr(importlib.import_module(name), "RENDER", "off"), "--board-port-base", str(board_base), "--allow-unpinned-firmware",
                   "--firmware", str(options.firmware)]
        # A private settings file: a scenario that changes a setting (golden114 switches board emulation) must not write the user's own.
        server_env = {k: v for k, v in os.environ.items() if not k.startswith("SMOOTHIE_BENCH__")} | {"XDG_CONFIG_HOME": str(folder / "config")}
        server = start(command, "server.log", env=server_env)
        vite = start([options.bunx, "vite", "--port", str(ui_port), "--strictPort"], "vite.log", cwd=ROOT / "ui",
                     env={**os.environ, "BENCH_SERVER_URL": f"http://127.0.0.1:{api_port}", "BENCH_VITE_CACHE": str(folder / "vite-cache")})
        wait_for(f"{api_url}/shop/catalogue", server)
        wait_for(ui_url, vite)
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(executable_path=options.chromium,
                                                 # WebGL runs on the graphics card (Vulkan): the CPU renderer (swiftshader) took ~230% CPU at ~3 frames/s on a
                                                 # test page, against ~5% at 60 frames/s, and the loops of golden runs starved the whole machine.
                                                 # GOLDEN_GL_ARGS replaces these flags, e.g. the swiftshader flags on a machine without a usable GPU.
                                                 args=os.environ.get("GOLDEN_GL_ARGS", GPU_GL_ARGS).split())
            width, height = (int(v) for v in os.environ.get("GOLDEN_VIEWPORT", "1280x800").split("x"))  # the plan's acceptance sizes: 1280x720, 1920x1080, 720x1080
            workshop = Workshop(browser.new_page(viewport={"width": width, "height": height}, device_scale_factor=getattr(importlib.import_module(name), "DEVICE_SCALE", 1)), api_url, ui_url, folder)
            mode = os.environ.get("GOLDEN_MODE", "")  # "reduced_motion" or "high_contrast": the browser's own preference, on top of the workshop's setting
            if mode == "reduced_motion":
                workshop.page.emulate_media(reduced_motion="reduce")
            elif mode == "high_contrast":
                workshop.page.emulate_media(forced_colors="active", contrast="more")

            def restart_server() -> None:
                """Stops this scenario's own server and starts it again on the same data folder."""
                nonlocal server
                os.killpg(server.pid, signal.SIGTERM)
                server.wait(timeout=60)
                server = start(command, f"server-{len(started)}.log", env=server_env)
                wait_for(f"{api_url}/shop/catalogue", server)

            workshop.restart_server = restart_server
            try:
                importlib.import_module(name).run(workshop)
            except Exception:
                emit("warning", browser_errors=workshop.errors[-10:])
                workshop.screenshot("failure")
                console = workshop.page.locator("[data-testid=control-console]")
                if console.count():
                    emit("warning", board_console=console.first.inner_text()[-3000:])
                emit("warning", items=[(i["item_id"], i["catalogue_id"], i["location"]) for i in workshop.items().values()])
                raise
            workshop.check(not workshop.errors, "no console or page errors", errors=workshop.errors)
            browser.close()
        emit("result", scenario=name, ok=True, folder=str(folder))
        return True
    except Exception as error:  # a failed scenario is a result, and the next one still runs
        emit("error", scenario=name, message=str(error), trace=traceback.format_exc(), folder=str(folder))
        return False
    finally:
        for process in started:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=30)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", type=Path, required=True, help="the smoothie-bench binary (bench-sim beside it)")
    parser.add_argument("--firmware", type=Path, default=ROOT / "out/firmware/smoothie-bench-firmware")
    parser.add_argument("--out", type=Path, required=True, help="scratch folder for data, logs and screenshots")
    parser.add_argument("--chromium", default="/usr/bin/chromium-browser")
    parser.add_argument("--bunx", default="bunx")
    parser.add_argument("scenarios", nargs="*", help="module names; default: every golden*.py here")
    options = parser.parse_args()
    # `timeout` and kill send SIGTERM; turn it into a normal exit so each scenario's finally block stops its servers, simulators and vite.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    options.out = options.out.resolve()
    names = options.scenarios or sorted(path.stem for path in Path(__file__).parent.glob("golden*.py"))
    passed = [run_scenario(name, options) for name in names]
    emit("summary", passed=sum(passed), failed=len(passed) - sum(passed))
    return 0 if all(passed) else 1


if __name__ == "__main__":
    sys.exit(main())
