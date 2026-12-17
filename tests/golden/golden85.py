"""Benchmark 85 (prints numbers, asserts only that the screen and the scene are alive): browser cost of a powered mill with and without a live panel screen.

Measures over 30 s each, with the board idle: main-thread busy seconds per second (Chromium `Performance` metrics, which do not depend on how loaded the computer is the way wall times do), frame gaps of the page,
and how many pictures of the screen arrived.
"""
from golden63 import _wait_for_board_socket
from workshop import emit

SECONDS = 30
SAMPLER = """() => {
  window.__gaps = []; let last = performance.now(); window.__raf_on = true;
  const tick = (now) => { window.__gaps.push(now - last); last = now; if (window.__raf_on) requestAnimationFrame(tick); };
  requestAnimationFrame(tick);
}"""


def metrics(cdp) -> dict:
    return {item["name"]: item["value"] for item in cdp.send("Performance.getMetrics")["metrics"]}


def measure(w, cdp, label: str) -> dict:
    w.page.evaluate(SAMPLER)
    first = metrics(cdp)
    frames_before = w.page.evaluate("() => (window.__panel_frames ? window.__panel_frames().map(r => r[1]) : [])")
    w.page.wait_for_timeout(SECONDS * 1000)
    last = metrics(cdp)
    gaps = sorted(w.page.evaluate("() => { window.__raf_on = false; return window.__gaps; }"))
    frames_after = w.page.evaluate("() => (window.__panel_frames ? window.__panel_frames().map(r => r[1]) : [])")
    seconds = last["Timestamp"] - first["Timestamp"]
    result = {
        "phase": label,
        "busy_s_per_s": round((last["TaskDuration"] - first["TaskDuration"]) / seconds, 3),
        "script_s_per_s": round((last["ScriptDuration"] - first["ScriptDuration"]) / seconds, 3),
        "layout_s_per_s": round((last["LayoutDuration"] - first["LayoutDuration"]) / seconds, 4),
        "style_s_per_s": round((last["RecalcStyleDuration"] - first["RecalcStyleDuration"]) / seconds, 4),
        "page_frames": len(gaps),
        "gap_ms_median": round(gaps[len(gaps) // 2], 1) if gaps else None,
        "gap_ms_p95": round(gaps[int(len(gaps) * 0.95) - 1], 1) if gaps else None,
        "gap_ms_max": round(gaps[-1], 1) if gaps else None,
        "screen_pictures": (max(frames_after) - max(frames_before)) if frames_after and frames_before else 0,
    }
    emit("result", **result)
    return result


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    mill = w.item("mill_desktop_3axis")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.wait("a live picture of the screen", lambda: any(r[0] == mill and r[1] >= 3 for r in w.page.evaluate("() => window.__panel_frames()")), 600)
    cdp = w.page.context.new_cdp_session(w.page)
    cdp.send("Performance.enable")
    w.page.wait_for_timeout(5000)
    selected = measure(w, cdp, "mill selected, live screen running")
    for frame in w.page.frames:
        counters = frame.evaluate("() => window.__snapshot || null") if "snapshot=1" in frame.url else None
        if counters:
            emit("result", phase="panel picture cost (hidden page, whole run)", **counters)
    w.page.keyboard.press("Escape")
    w.page.mouse.click(40, 700)
    w.page.wait_for_timeout(3000)
    deselected = measure(w, cdp, "nothing selected")
    w.check(selected["page_frames"] > 0 and deselected["page_frames"] > 0, "the page kept drawing", selected=selected, deselected=deselected)
