"""Golden scenario 115: machining inspection on a real-firmware mill (plan improve-6). A pocket is cut with the
inspection tools never touched; the simulator's section, starting stock and part trace are checked through the API in
both resolution modes; in the machine view the section gauge, starting-stock comparison, motion trace and calipers
are used by pointer and keys; leaving the view stops all inspection traffic. The stock is then reset and the same
pocket cut again with the gauge and trace active: stock checksum, removed volume and firmware position must match."""
import base64
import json
import struct
import time
import urllib.request

POCKET = ("G21\nG90\nG0 Z5\nG0 X11.5 Y-1.5\nM3 S10000\nG4 S{dwell}\n"
          + "".join(f"G0 X11.5 Y-1.5\nG1 Z{z} F300\nG1 X18.5 Y-1.5 F600\nG1 Y0\nG1 X11.5\nG1 Y1.5\nG1 X18.5\nG0 Z0.5\n"
                    for z in (-1, -2))
          + "G0 Z5\nM5\n")


def raw(w, path: str, method: str = "GET", body: bytes | None = None):
    request = urllib.request.Request(w.api_url + path, data=body, method=method,
                                     headers={"content-type": "application/json"} if body else {})
    for attempt in range(60):
        try:
            with urllib.request.urlopen(request) as answer:
                return answer.status, answer.headers.get("content-type", ""), answer.read()
        except urllib.error.HTTPError as error:
            if error.code != 503 or attempt == 59:
                return error.code, error.headers.get("content-type", ""), error.read()
            time.sleep(1)


def section(w, base: str, axis: str, at: float, **extra):
    query = "&".join([f"axis={axis}", f"coordinate_mm={at}"] + [f"{k}={v}" for k, v in extra.items()])
    status, _, body = raw(w, f"{base}/inspection/section?{query}")
    w.check(status == 200, f"section {axis}={at:.2f} {extra}", status=status, body=body[:200].decode(errors="replace"))
    found = json.loads(body)
    ids = base64.b64decode(found["material_ids_b64"])
    return found, ids


def enter_view(w, mill) -> None:
    """Into the machine view by the frame click, falling back to the card's button (as `rail_do` does)."""
    page = w.page
    in_view = lambda: page.evaluate("() => window.__workshop.where('rail:section') !== null")
    w.enter_machine(mill)
    page.wait_for_timeout(1500)
    if not in_view():
        w.select(mill)
        page.get_by_role("button", name="Open the machine view").click()
        page.wait_for_timeout(1500)
    page.evaluate("document.activeElement && document.activeElement.blur()")
    w.wait("the rail in view", in_view, 120)


def sim_memory() -> dict:
    """Peak and current resident memory, MB, of the simulator processes this scenario started."""
    import os
    mine, found = {os.getpid()}, {}
    procs = [d for d in os.listdir("/proc") if d.isdigit()]
    for _ in range(4):  # parents before children: a few passes reach grandchildren
        for pid in procs:
            try:
                status = open(f"/proc/{pid}/status").read()
            except OSError:
                continue
            fields = dict(line.split(":", 1) for line in status.splitlines() if ":" in line)
            if int(fields.get("PPid", "0").strip()) in mine:
                mine.add(int(pid))
                if fields.get("Name", "").strip().startswith("smoothie-bench-"):
                    kb = lambda key: int(fields.get(key, "0 kB").split()[0])
                    found[f'{fields["Name"].strip()}:{pid}'] = {"peak_mb": round(kb("VmHWM") / 1024), "now_mb": round(kb("VmRSS") / 1024)}
    return found


def run(w) -> None:
    page = w.page
    page.wait_for_selector("[data-testid=workshop-canvas]", timeout=300_000)
    renderer = page.evaluate("""() => {
        const gl = document.querySelector('[data-testid=workshop-canvas]').getContext('webgl2');
        return gl.getParameter(gl.getExtension('WEBGL_debug_renderer_info').UNMASKED_RENDERER_WEBGL);
    }""")
    w.check(not any(s in renderer.lower() for s in ("swiftshader", "llvmpipe", "software")), "hardware room renderer", renderer=renderer)
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    stock_id = "stock_aluminum_6061_block_100_x_100_x_20"
    wanted = [mill_id, "vise_machine_100_mm", stock_id, "endmill_3mm", "caliper_150"]
    w.order(wanted)
    w.open_parcels()
    mill, vise, stock, tool, _calipers = (w.item(i) for i in wanted)
    for part in (vise, stock, tool):
        w.put_on(part, mill)
    w.hold(mill, stock, "vised")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece", w.pieces)[0]
    corner_x, corner_y = piece["origin_in_machine_mm"][0], -piece["origin_in_machine_mm"][1] - 50
    w.connect_control()
    w.home()
    for line in ("G90", "G0 Z-30 F900", f"G0 X{corner_x:.2f} Y{corner_y:.2f} F3000", "M400"):
        w.send(line)
    w.settle()
    w.send("G10 L20 P1 X0 Y0")
    w.send("G0 Z-40 F600")
    w.settle()
    w.send("G10 L20 P1 Z0")
    w.settle()

    # Cut 1, inspection never touched. Both cuts run in full resolution: in optimized mode tile levels follow
    # the camera, and the checksum covers levels, so only full resolution makes the two stocks comparable.
    w.put(f"/sessions/{w.session()}/workpieces/wk_{stock}/resolution", {"mode": "full"})
    w.run_program("pocket.gcode", POCKET.format(dwell=3), 2)
    w.wait("the pocket to start", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0) > 0, 600)
    w.steady("the pocket to finish", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0))
    w.settle()
    first = w.pieces()[0]
    first_position = page.inner_text("[data-testid=control-position]")
    # 10 x 6 mm, 2 mm deep, four 1.5 mm corner radii left: about 116 mm3.
    w.check(95 < first["removed_mm3"] < 135, "the pocket was cut", removed_mm3=first["removed_mm3"])
    w.check(first.get("added_mm3") in (0, 0.0), "a mill adds no material", added_mm3=first.get("added_mm3"))
    w.close_computer()

    base = f"/sessions/{w.session()}/workpieces/{first['id']}"
    top = first["bounds_max_mm"][2]
    origin = first["origin_in_machine_mm"]
    for mode in ("optimized", "full"):
        w.put(f"{base}/resolution", {"mode": mode})
        page.wait_for_timeout(1500)
        up, up_ids = section(w, base, "z", top - 1, quality="settled", epoch=first["epoch"])
        down, down_ids = section(w, base, "z", top - 3, quality="settled")
        _, was_up = section(w, base, "z", top - 1, source="baseline", quality="settled")
        _, was_down = section(w, base, "z", top - 3, source="baseline", quality="settled")
        # The grid reaches half a sample past the stock: count only cells the starting stock filled.
        removed = lambda now, was: sum(1 for a, b in zip(now, was) if a == 0 and b != 0)
        cell = up["spacing_mm"] ** 2
        air_up = removed(up_ids, was_up) * cell
        w.check(45 < air_up < 70, f"{mode}: the section 1 mm under the top shows the pocket as air", air_mm2=air_up, spacing_mm=up["spacing_mm"], quality=up["quality"], cutoff_op=up["cutoff_op"], cells=len(up_ids))
        w.check(removed(down_ids, was_down) == 0, f"{mode}: 3 mm under the top the pocket floor is solid", removed_cells=removed(down_ids, was_down))
        w.check(abs(up["coordinate_mm"] - (top - 1)) <= up["spacing_mm"], f"{mode}: the answer is in the part frame", coordinate_mm=up["coordinate_mm"], origin=origin)
        w.check(was_up.count(0) == was_down.count(0) and len(was_up) == len(up_ids), f"{mode}: the starting stock has no pocket", air_up=was_up.count(0), air_down=was_down.count(0))
        if mode == "optimized":
            optimized_up = up_ids
        else:
            w.check(up_ids == optimized_up, "settled sections are identical in optimized and full resolution", differing=sum(1 for a, b in zip(up_ids, optimized_up) if a != b))
    # Static bracket: at rest, in full resolution and outside the view, a burst of every query leaves the stock bit-equal.
    page.wait_for_timeout(1000)
    before = w.pieces()[0]
    for _ in range(3):
        section(w, base, "x", 15, quality="settled")
        section(w, base, "y", 0, quality="preview")
        raw(w, f"{base}/inspection/baseline?epoch={first['epoch']}")
        raw(w, f"{base}/inspection/trace?limit=4096")
    after = w.pieces()[0]
    w.check(after["checksum"] == before["checksum"] and after["removed_mm3"] == before["removed_mm3"],
            "a burst of inspection queries at rest leaves the stock bit-equal", before=before["checksum"], after=after["checksum"])
    w.put(f"{base}/resolution", {"mode": "optimized"})
    status, kind, body = raw(w, f"{base}/inspection/baseline?epoch={first['epoch']}")
    w.check(status == 200 and body[:4] == b"SBIB", "the starting stock comes as SBIB geometry", status=status, content_type=kind, bytes=len(body))
    status, _, body = raw(w, f"{base}/inspection/section?axis=z&coordinate_mm={top - 1}&epoch={first['epoch'] + 7}")
    w.check(status == 409 and b"inspection_stale" in body, "an old epoch is refused as stale", status=status)
    status, _, body = raw(w, f"{base}/inspection/trace?limit=4096")
    trace = json.loads(body)
    kinds = {r["category"] for r in trace["records"]}
    w.check(status == 200 and "cutting" in kinds and trace["total_tip_mm"] > 50 and trace["elapsed_us"] > 0, "the part trace holds the executed cut", kinds=sorted(kinds), total_tip_mm=trace["total_tip_mm"], elapsed_s=trace["elapsed_us"] / 1e6, records=len(trace["records"]), gap=trace["gap"])
    cut = [r for r in trace["records"] if r["category"] == "cutting" and r["t1_us"] > r["t0_us"]]
    speeds = sorted(60e6 * sum((a - b) ** 2 for a, b in zip(r["to_mm"], r["from_mm"])) ** 0.5 / (r["t1_us"] - r["t0_us"]) for r in cut)
    w.check(bool(speeds) and 500 < speeds[len(speeds) // 2] < 700, "median cutting speed is the commanded 600 mm/min", median=speeds[len(speeds) // 2] if speeds else None)

    # In the machine view, by pointer and keys.
    sample = lambda: page.evaluate("() => window.__workshop.inspection()")
    enter_view(w, mill)
    corner = page.locator("canvas").first.bounding_box()
    def seen(what, cond, timeout):
        """Wait, and on a timeout record what inspection showed before failing."""
        try:
            w.wait(what, cond, timeout)
        except AssertionError:
            focus = page.evaluate("""() => ({ held: window.__workshop.held_tool(), has_focus: document.hasFocus(), focus: document.activeElement && (document.activeElement.tagName + '#' + document.activeElement.id + '.' + String(document.activeElement.className).slice(0, 60)), frames: [...document.querySelectorAll('iframe')].map(f => (f.title || '') + (f.inert || f.closest('[inert]') ? ' (inert)' : '')), dialogs: [...document.querySelectorAll('[role=dialog]')].map(e => e.getAttribute('aria-label') || String(e.className).slice(0, 40)) })""")
            w.check(True, f"inspection state when '{what}' timed out", sample=sample(), focus=focus)
            w.screenshot("timeout")
            raise

    live_drawn = lambda: ((sample() or {}).get("live") or {}).get("root_visible") is True
    seen("the live machined stock drawn in the machine view", live_drawn, 90)

    def at(name):
        spot = page.evaluate("n => window.__workshop.where(n)", name)
        return None if spot is None else (corner["x"] + spot["x"], corner["y"] + spot["y"])

    def stock_xy():
        """A canvas point over the stock: its centre when that is on screen, else the visible stock point closest to it."""
        spot = page.evaluate("""([id, w, h]) => {
            const c = window.__workshop.screen_position(id), ws = window.__workshop;
            if (c && c.x >= 0 && c.y >= 0 && c.x <= w && c.y <= h && ws.under(c.x, c.y) === id) return c;
            let best = null, d = Infinity;
            for (let y = 10; y < h; y += 16) for (let x = 10; x < w; x += 16) {
                if (ws.under(x, y) !== id) continue;
                const e = c ? (x - c.x) ** 2 + (y - c.y) ** 2 : 0;
                if (e < d) { d = e; best = { x, y }; }
            }
            return best ?? c;
        }""", [stock, corner["width"], corner["height"]])
        return corner["x"] + spot["x"], corner["y"] + spot["y"]

    def take(rail_name):
        """Take a tool off the rail by pointer; when the far end of the rail is off-screen, step along it with U."""
        tool = rail_name.split(":")[1]
        held = lambda: page.evaluate("() => window.__workshop.held_tool()")
        spot = at(rail_name)
        if spot is not None and 0 <= spot[0] - corner["x"] <= corner["width"] and 0 <= spot[1] - corner["y"] <= corner["height"]:
            page.mouse.click(*spot)
            page.wait_for_timeout(500)
        route = "pointer"
        if held() != tool:
            route = "keyboard"
            page.evaluate("document.activeElement && document.activeElement.blur()")
            for _ in range(16):
                before = held()
                if before == tool:
                    break
                page.keyboard.press("u")
                # The busy page may handle a key late: wait for this press to land before the next one.
                for _ in range(40):
                    page.wait_for_timeout(100)
                    if held() != before:
                        break
        if held() != tool:
            w.screenshot(f"take-{tool}-failed")
            state = page.evaluate("""() => ({ held: window.__workshop.held_tool(), has_focus: document.hasFocus(), focus: document.activeElement && (document.activeElement.tagName + '#' + document.activeElement.id + '.' + String(document.activeElement.className).slice(0, 60)), frames: [...document.querySelectorAll('iframe')].map(f => (f.title || '') + (f.inert || f.closest('[inert]') ? ' (inert)' : '')) })""")
            w.check(False, f"the {tool} tool is in hand", route=route, spot=spot, state=state, corner=corner)
        w.check(True, f"the {tool} tool is in hand", route=route, spot=spot)

    def use_on_stock(rail_name, done, drag=0):
        take(rail_name)
        x, y = stock_xy()
        for dy in (0, -20, 20, -40, 40, -60):
            for dx in (0, -40, 40, -80, 80):
                page.mouse.move(x + dx, y + dy)
                page.mouse.down()
                if drag:
                    page.mouse.move(x + dx, y + dy + drag, steps=6)
                page.mouse.up()
                for _ in range(6):
                    page.wait_for_timeout(500)
                    if done():
                        return True
        under_ids = page.evaluate("""([w, h]) => { const n = {}; for (let y = 10; y < h; y += 20) for (let x = 10; x < w; x += 20) { const id = window.__workshop.under(x, y) ?? 'none'; n[id] = (n[id] ?? 0) + 1; } return n; }""", [corner["width"], corner["height"]])
        w.check(True, "what lies under the pointer", spot=[x, y], sample=sample(), chain=page.evaluate("([a, b]) => window.__workshop.hit_names(a, b)", [x - corner["x"], y - corner["y"]]), stock=stock, under=under_ids, camera=page.evaluate("() => window.__workshop.camera()"), centre=page.evaluate("id => window.__workshop.screen_position(id)", stock))
        w.screenshot("stock-miss")
        return False

    w.check(use_on_stock("rail:section", lambda: (sample() or {}).get("section") is not None, drag=-12), "the section gauge places a plane on the part")
    seen("a settled section cap", lambda: ((sample() or {}).get("cap") or {}).get("quality") == "settled" and sample()["cap_drawn"], 60)
    placed = sample()
    w.screenshot("section")
    page.keyboard.press("ArrowUp")
    seen("the plane to move one pitch", lambda: abs(sample()["section"]["coordinate_mm"] - placed["section"]["coordinate_mm"]) > 1e-6, 30)
    page.keyboard.press("Space")
    seen("the cut-away side to flip", lambda: sample()["section"]["keep_positive"] != placed["section"]["keep_positive"], 30)
    page.keyboard.press("Enter")
    seen("the plane to turn to another axis", lambda: sample()["section"]["axis"] != placed["section"]["axis"], 30)
    seen("the turned plane's cap", lambda: sample()["cap_drawn"] and sample()["cap"]["axis"] == sample()["section"]["axis"], 60)
    w.screenshot("section-turned")
    held = sample()["section"]
    # Records what could end a held B (keyup, blur, hidden tab) in case the comparison stops on its own.
    page.evaluate("""() => { const log = window.__compare_events = []; const t0 = performance.now(); for (const [target, type] of [[window, 'keyup'], [window, 'blur'], [window, 'focus'], [document, 'visibilitychange'], [window, 'keydown']]) target.addEventListener(type, e => log.push({ type, key: e.key ?? null, t: Math.round(performance.now() - t0), hidden: document.hidden }), true); }""")
    page.keyboard.down("b")
    try:
        w.wait("the comparison to begin", lambda: sample()["comparing"], 30)
    except AssertionError:
        w.check(False, "holding B begins the comparison", events=page.evaluate("window.__compare_events"), sample=sample())
    try:
        w.wait("the starting stock shown", lambda: sample()["comparing"] and sample()["baseline_triangles"] > 0 and sample()["live_hidden"], 60)
    except AssertionError:
        w.check(False, "the comparison stays on while B is held", events=page.evaluate("window.__compare_events"), sample=sample())
    seen("the starting stock shown", lambda: sample()["comparing"] and sample()["baseline_triangles"] > 0 and sample()["live_hidden"], 60)
    w.screenshot("starting-stock")
    page.keyboard.up("b")
    seen("the part back", lambda: not sample()["comparing"] and not sample()["live_hidden"], 30)
    w.check(sample()["section"] == held, "comparison returns the same plane, axis and side", before=held, after=sample()["section"])
    # Resource budget under repeated drag: 60 arrow steps of the gauge in about one second.
    burst = []
    page.on("request", lambda r: burst.append(r.url) if "/inspection/section" in r.url else None)
    frame_stats = "() => { const f = window.__frames; const d = f.t.slice(1).map((t, i) => t - f.t[i]).sort((a, b) => a - b); return { n: d.length, fps: d.length / Math.max(1e-3, (f.t[f.t.length - 1] - f.t[0]) / 1000), p50: d[d.length >> 1], p95: d[Math.floor(d.length * 0.95)], max: d[d.length - 1], heap_min: Math.min(...f.heap), heap_max: Math.max(...f.heap), long: f.long, worker_gap: f.worker_gap }; }"
    record_frames = """() => { const f = window.__frames = { t: [], heap: [], long: [], worker_gap: 0 };
        // What ran in each frame over 200 ms, and the longest gap of a timer on another thread: a page freeze leaves that timer alone.
        new PerformanceObserver(l => { for (const e of l.getEntries()) if (e.duration > 200 && window.__frames === f) f.long.push({ at: Math.round(e.startTime - (f.t[0] || 0)), ms: Math.round(e.duration), blocking_ms: Math.round(e.blockingDuration), draw_ms: Math.round(e.startTime + e.duration - e.renderStart), scripts: e.scripts.map(s => `${s.invoker} ${s.sourceFunctionName} ${s.sourceURL.split('/').pop()}:${s.sourceCharPosition} ${Math.round(s.duration)} ms`) }); }).observe({ type: 'long-animation-frame' });
        window.__gap_worker ||= new Worker(URL.createObjectURL(new Blob(['let last = performance.now(); setInterval(() => { const now = performance.now(); postMessage(now - last); last = now; }, 20)'])));
        window.__gap_worker.onmessage = m => { f.worker_gap = Math.max(f.worker_gap, Math.round(m.data)); };
        const tick = (t) => { if (window.__frames !== f) return; f.t.push(t); if (performance.memory) f.heap.push(performance.memory.usedJSHeapSize); if (f.t.length < 900) requestAnimationFrame(tick); }; requestAnimationFrame(tick); }"""
    camera = lambda: json.dumps(page.evaluate("() => window.__workshop.camera()"))
    def timed(keys) -> dict:
        """Frame statistics while the keys are pressed, 16 ms apart, with the frames the room really drew."""
        drawn, views = page.evaluate("() => window.__workshop.counters().drawn"), {camera()}
        page.evaluate(record_frames)
        for i, k in enumerate(keys):
            page.keyboard.press(k)
            page.wait_for_timeout(16)
            if i == len(keys) // 2:
                views.add(camera())
        return page.evaluate(frame_stats) | {"drawn": page.evaluate("() => window.__workshop.counters().drawn") - drawn, "views": len(views)}
    # The machine's panel is a smoothie-control page in a frame on this same thread. While it loads it decodes all its
    # screens, in blocks of up to 2 s; that is not inspection work, so wait for it to end (its cost is recorded).
    page.evaluate("""() => { const p = window.__panel_load = { blocks: 0, total_ms: 0, longest_ms: 0, last: performance.now() };
        new PerformanceObserver(l => { for (const e of l.getEntries()) {
            const own = e.scripts.filter(s => s.sourceURL.includes('/control/assets/src-'));
            const ms = own.reduce((sum, s) => sum + s.duration, 0);
            // A long room frame can include a routine panel callback. Wait only for blocks the panel itself causes.
            if (ms < 50) continue;
            p.blocks += 1; p.total_ms = Math.round(p.total_ms + ms); p.longest_ms = Math.max(p.longest_ms, Math.round(ms)); p.last = performance.now();
        } }).observe({ type: 'long-animation-frame', buffered: true }); }""")
    load_started = time.monotonic()
    while time.monotonic() - load_started < 90 and page.evaluate("() => performance.now() - window.__panel_load.last") < 5000:
        page.wait_for_timeout(250)
    panel = page.evaluate("() => ({ ...window.__panel_load, quiet_ms: performance.now() - window.__panel_load.last })")
    w.check(panel["quiet_ms"] >= 5000, "the machine's panel page finishes loading", panel=panel, waited_s=round(time.monotonic() - load_started, 1))
    page.evaluate(record_frames)
    page.wait_for_timeout(3000)
    idle = page.evaluate(frame_stats)  # recorded only: the room skips drawing while nothing moves
    # Another tool can end up in hand after the comparison; the arrows step the plane only with the gauge held.
    if page.evaluate("() => window.__workshop.held_tool()") != "section":
        take("rail:section")
    page.evaluate("document.activeElement && document.activeElement.blur()")
    # The gauge clamps at the stock's faces: an earlier step may have left it at the top, so step away from it.
    before_try = sample()["section"]["coordinate_mm"]
    page.keyboard.press("ArrowUp")
    page.wait_for_timeout(300)
    if abs(sample()["section"]["coordinate_mm"] - before_try) < 1e-6:
        page.keyboard.press("ArrowDown")
        page.wait_for_timeout(300)
        if abs(sample()["section"]["coordinate_mm"] - before_try) < 1e-6:
            w.screenshot("burst-keys-ignored")
            state = page.evaluate("""() => ({ held: window.__workshop.held_tool(), focus: document.activeElement && (document.activeElement.tagName + '#' + document.activeElement.id + '.' + document.activeElement.className), camera: window.__workshop.camera(), overlays: [...document.querySelectorAll('[role=dialog],[aria-modal=true]')].map(e => e.getAttribute('aria-label') || e.className) })""")
            w.check(False, "the arrow keys step the held gauge before the burst", before_mm=before_try, state=state, sample=sample())
        page.keyboard.press("ArrowUp")
        page.wait_for_timeout(300)
    key = "ArrowDown" if abs(sample()["section"]["coordinate_mm"] - before_try) < 1e-6 or sample()["section"]["coordinate_mm"] > top - 3 else "ArrowUp"
    memory_before = sim_memory()
    start_mm = sample()["section"]["coordinate_mm"]
    # The same scene and cap drawn with the camera turning, before and after the gauge: other work moves the host's speed.
    turning = [timed(["j"] * 30 + ["l"] * 30)]
    burst.clear()
    started = time.monotonic()
    frames = timed([key] * 60)
    burst_s = time.monotonic() - started
    seen("the settled section after the burst", lambda: (sample() or {}).get("cap_drawn") and abs(sample()["section"]["coordinate_mm"] - start_mm) > 1, 30)
    page.wait_for_timeout(1500)
    through = page.evaluate(frame_stats)  # the recording runs on, so this covers building the settled section image too
    requests = len(burst)
    turning.append(timed(["j"] * 30 + ["l"] * 30))
    w.check(requests <= burst_s / 0.1 + 3, "60 quick steps send at most one preview per 100 ms plus the settled answer",
            section_requests=requests, burst_s=round(burst_s, 2), moved_mm=sample()["section"]["coordinate_mm"] - start_mm)
    w.check(True, "simulator memory around the gauge burst (peak = high-water mark since start)", before=memory_before, after=sim_memory())
    drawing = min(t["fps"] for t in turning)
    w.check(all(t["views"] == 2 and t["drawn"] >= 0.5 * t["n"] for t in turning), "J and L turn the camera and the room draws it", turning=turning)
    w.check(frames["fps"] >= 0.5 * drawing and through["max"] < 1000,
            "frames keep coming while the gauge moves (at least half the rate of turning the camera, no frame over 1 s up to the settled image)",
            frames=frames, through_settled=through, turning=turning, idle=idle, heap_growth_mb=(frames["heap_max"] - frames["heap_min"]) / 1e6)
    w.check(use_on_stock("rail:trace", lambda: (sample() or {}).get("trace") and sample()["trace_records"] > 0), "the motion trace draws the executed cut")
    totals = sample()["totals"]
    w.check(totals and totals["total_tip_mm"] > 50, "the trace totals reach the room", totals=totals)
    w.screenshot("trace")
    take("rail:calipers")
    page.wait_for_timeout(500)
    x, y = stock_xy()
    for dx in (0, -30, 30, -60):
        page.mouse.click(x + dx - 25, y)
        page.wait_for_timeout(700)
        page.mouse.click(x + dx + 25, y)
        page.wait_for_timeout(1500)
        if (sample() or {}).get("calipers"):
            break
    reading = (sample() or {}).get("calipers")
    w.check(bool(reading) and "mm" in reading and "samples" in reading, "calipers give a span with its sample spacing", reading=reading)
    w.screenshot("calipers")
    traffic = []
    page.on("request", lambda r: traffic.append(r.url) if "/inspection/" in r.url else None)
    rail_shown = lambda: page.evaluate("() => window.__workshop.where('rail:section') !== null || window.__workshop.where('rail:vised') !== null")
    for _ in range(4):
        w.leave_machine_view()
        page.wait_for_timeout(1500)
        if not rail_shown():
            break
    w.check(not rail_shown(), "the machine view is left", camera=page.evaluate("() => window.__workshop.camera()?.item ?? null"))
    page.wait_for_timeout(1500)
    traffic.clear()
    page.wait_for_timeout(4000)
    w.check(not traffic, "no inspection traffic after leaving the machine view", requests=traffic[:5], live=sample())

    # Cuts 2 and 3: the same program on reset stock, first with inspection untouched (the control), then with the
    # gauge and trace active while it runs. A live firmware run is compared against a live firmware run.
    def recut(name, mode):
        status, _, body = raw(w, f"{base}/reset", "POST", b"{}")
        w.check(status == 200, f"the stock is reset for the {name} cut", status=status)
        w.put(f"{base}/resolution", {"mode": "full"})
        w.computer("control")
        w.run_program(f"{name}.gcode", POCKET.format(dwell=12), 1)
        w.close_computer()
        if mode != "off":
            enter_view(w, mill)
        if mode == "tools":
            w.check(use_on_stock("rail:section", lambda: (sample() or {}).get("section") is not None, drag=-8), "gauge placed during the inspected cut")
            use_on_stock("rail:trace", lambda: (sample() or {}).get("trace"))
        seen(f"the {name} pocket to start", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0) > 0, 600)
        w.steady(f"the {name} pocket to finish", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0))
        if mode != "off":
            w.screenshot(f"{name}-cut")
            w.leave_machine_view()
        w.computer("control")
        w.settle()
        piece = w.pieces()[0]
        position = page.inner_text("[data-testid=control-position]")
        w.close_computer()
        _, cells = section(w, base, "z", top - 1, quality="settled")
        w.check(True, f"the {name} cut", checksum=piece["checksum"], removed_mm3=piece["removed_mm3"], position=position)
        return piece, position, cells

    # Full resolution keeps the simulator busy while it cuts: a status query that misses its budget answers 503
    # and the page asks again (the trace poll every 250 ms). Those replies are counted here, not page faults.
    seen_errors = len(w.errors)
    cuts = {name: recut(name, mode) for name, mode in (("control", "off"), ("control2", "off"), ("viewed", "view"), ("inspected", "tools"))}
    busy = [e for e in w.errors[seen_errors:] if "status of 503" in e]
    w.errors[seen_errors:] = [e for e in w.errors[seen_errors:] if "status of 503" not in e]
    w.check(len(busy) <= 20, "busy replies while cutting at full resolution stay few and are retried",
            busy=len(busy), paths=sorted({e.split("/api/v1/")[-1].split("?")[0].split("/")[-1] for e in busy}))
    # A full-resolution section that misses its budget on a loaded host also answers busy (inspection_busy); the
    # page keeps the last image and asks again, and every check above saw the settled answer. Count, not fault.
    # The collision poll (/warnings) is the same: it asks again every second from the same place.
    is_busy = lambda e: "status of 503" in e and ("/inspection/" in e or "/warnings?" in e)
    earlier = [e for e in w.errors[:seen_errors] if is_busy(e)]
    w.errors[:seen_errors] = [e for e in w.errors[:seen_errors] if not is_busy(e)]
    kinds: dict[str, int] = {}
    for e in earlier:
        url = e.split("/inspection/")[-1].split("/")[-1]
        key = url.split("?")[0] + ("" if "quality=" not in url else ":" + url.split("quality=")[1].split("&")[0])
        kinds[key] = kinds.get(key, 0) + 1
    w.check(len(earlier) <= 80, "busy inspection replies before the recuts stay bounded and are retried", busy=len(earlier), kinds=kinds)
    differ = lambda a, b: sum(1 for x, y in zip(cuts[a][2], cuts[b][2]) if x != y)
    spread = {f"{a}-{b}": {"volume_mm3": cuts[b][0]["removed_mm3"] - cuts[a][0]["removed_mm3"], "section_cells": differ(a, b),
                           "same_checksum": cuts[a][0]["checksum"] == cuts[b][0]["checksum"]}
              for a, b in (("control", "control2"), ("control", "viewed"), ("control", "inspected"), ("control2", "inspected"))}
    w.check(True, "cut-to-cut spread (identical program on reset stock)", spread=spread)
    w.check(len({c[1] for c in cuts.values()}) == 1, "every cut ends at the same firmware position", positions={k: c[1] for k, c in cuts.items()})
    w.check(True, "simulator memory after the four cuts with and without inspection", memory=sim_memory())
    late = [e for e in w.errors if is_busy(e)]  # the polls go on after the last cut
    w.errors[:] = [e for e in w.errors if not is_busy(e)]
    w.check(len(busy) + len(late) <= 20, "busy replies after the recuts stay within the same bound", busy=len(busy), late=late)
    noise = abs(spread["control-control2"]["volume_mm3"])
    if spread["control-control2"]["same_checksum"]:
        w.check(spread["control-inspected"]["same_checksum"], "inspection on and off give the same stock checksum", spread=spread)
    else:
        # Live runs are not bit-reproducible (cuts without inspection differed by up to 0.10 mm3 and 5 cells): a coarse
        # bound only. The exact on/off proofs are the simulator replay and probe tests.
        w.check(abs(spread["control-inspected"]["volume_mm3"]) <= max(2 * noise, 0.2), "the inspected cut removes the control volume within 0.2 mm3 (or twice this run's control spread)", noise_mm3=noise, spread=spread)
