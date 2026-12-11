"""Golden scenario 19: frame rate of a 12-bench workshop, seen as one bench and as the whole row."""

FRAMES = """() => new Promise(resolve => {
    const times = [];
    const step = now => {
        times.push(now);
        // Keeps the idle redraw saver awake, so every frame timed here is a drawn one.
        window.dispatchEvent(new Event('wheel'));
        if (times.length < 2 || now - times[0] < 8000) { requestAnimationFrame(step); return; }
        const gaps = times.slice(1).map((time, index) => time - times[index]).sort((a, b) => a - b);
        resolve({ frames: gaps.length, mean_ms: (now - times[0]) / gaps.length, p95_ms: gaps[Math.floor(gaps.length * 0.95)] });
    };
    requestAnimationFrame(step);
})"""

RENDERER = """() => { const gl = document.createElement('canvas').getContext('webgl2');
    const info = gl.getExtension('WEBGL_debug_renderer_info'); return info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : 'unknown'; }"""


def run(w) -> None:
    def slots() -> int:
        return len(w.get("/workshops/default")["slots"])

    w.order(["caliper_150", "mill_desktop_3axis"])
    w.open_parcels()
    for count in range(2, 13):
        w.page.click("[data-testid=workshop-add-right]")
        w.wait(f"{count} benches", lambda: slots() == count, 120)
    w.page.wait_for_timeout(5000)
    renderer = w.page.evaluate(RENDERER)
    one = w.page.evaluate(FRAMES)
    w.page.click("[data-testid=workshop-row]")
    w.page.wait_for_timeout(5000)
    row = w.page.evaluate(FRAMES)
    w.screenshot("twelve-benches")
    w.check(True, "measured a 12-bench workshop", renderer=renderer, one_bench=one, whole_row=row)
