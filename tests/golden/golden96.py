"""Golden scenario 96: workshop polish, usable rectangle and explained disabled controls. With a machine delivered and powered on, at 1280x720,
1920x1080 and 720x1080, at interface scales 100 and 150, with the room's selected-item panel, the settings panel, the machine view and the
control dock open in turn: every visible control of the workshop page lies inside the window or inside a scrolling area that can reach
it, and every disabled button says why (title, description or label)."""

SIZES = [(1280, 720), (1920, 1080), (720, 1080)]
COMBOS = [(100, ""), (150, ""), (150, "high_contrast"), (150, "reduced_motion")]  # interface scale and the display mode switched on

SCAN = """
() => {
    const out = { escaped: [], silent: [] };
    const view = { w: window.innerWidth, h: window.innerHeight };
    const scrolls = el => { for (let p = el.parentElement; p; p = p.parentElement) {
        const s = getComputedStyle(p); if (/(auto|scroll)/.test(s.overflowY + s.overflowX) && (p.scrollHeight > p.clientHeight + 1 || p.scrollWidth > p.clientWidth + 1)) return true; } return false; };
    const label = el => (el.getAttribute('data-testid') || el.getAttribute('aria-label') || el.textContent || el.tagName).trim().slice(0, 40);
    for (const el of document.querySelectorAll('button, input, select, textarea, a[href], [role=button]')) {
        if (el.closest('iframe') || el.closest('.workshop__sr') || el.closest('header, nav, footer, [class*=skip]')) continue;  // the app's own top bar and status footer are outside the workshop
        const r = el.getBoundingClientRect();
        const style = getComputedStyle(el);
        if (r.width === 0 || r.height === 0 || style.visibility === 'hidden' || style.display === 'none' || el.closest('[hidden], [aria-hidden=true]')) continue;
        const inside = r.left >= -1 && r.top >= -1 && r.right <= view.w + 1 && r.bottom <= view.h + 1;
        if (!inside && !scrolls(el)) out.escaped.push(label(el) + ' ' + [r.left, r.top, r.right, r.bottom].map(Math.round).join(','));
        if (el.disabled && !(el.title || el.getAttribute('aria-description') || el.getAttribute('aria-describedby') || el.getAttribute('aria-label') || (el.textContent || '').trim())) out.silent.push(label(el));
    }
    return out;
}
"""


def run(w) -> None:
    page = w.page
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    w.order([mill_id])
    w.open_parcels()
    mill = w.item(mill_id)
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("the mill to be switched on", lambda: w.items()[mill]["state"]["powered"], 240)
    for label in ("room", "machine view"):
        if label == "machine view":
            w.select(mill)
            page.click("[data-testid=item-machine-view]")
        page.wait_for_timeout(2500)
        before = page.evaluate("() => window.__workshop.counters()")
        page.wait_for_timeout(5000)
        after = page.evaluate("() => window.__workshop.counters()")
        gaps = page.evaluate("() => new Promise(done => { const t = []; let last = performance.now(); const tick = now => { t.push(now - last); last = now; t.length < 120 ? requestAnimationFrame(tick) : done(t.slice(1)); }; requestAnimationFrame(tick); })")
        gaps.sort()
        w.check(True, "measured browser frame interval", view=label, median_ms=round(gaps[len(gaps) // 2], 1), p95_ms=round(gaps[int(len(gaps) * 0.95)], 1))
        frames = after["drawn"] - before["drawn"]
        w.check(True, "measured drawing cost", view=label, frames_per_second=round(frames / 5, 1), idle_skips_per_second=round((after["skipped_idle"] - before["skipped_idle"]) / 5, 1),
                draw_calls_per_frame=after["draw_calls"], triangles_per_frame=after["triangles"])
    for _ in range(3):
        page.keyboard.press("Escape")
        page.wait_for_timeout(300)
    for scale, mode in COMBOS:
        if not page.locator("[data-testid=setting-interface-scale]").count():
            page.click("[data-testid=workshop-settings-toggle]")
        page.select_option("[data-testid=setting-interface-scale]", str(scale))
        for key in ("high_contrast", "reduced_motion"):
            page.set_checked(f"[data-testid=setting-{key}]", key == mode)
        page.wait_for_timeout(800)
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        for width, height in SIZES:
            page.set_viewport_size({"width": width, "height": height})
            page.wait_for_timeout(800)
            for state in ("room panel", "settings", "machine view", "dock"):
                page.evaluate("() => (document.activeElement as HTMLElement | null)?.blur?.()".replace(" as HTMLElement | null", ""))
                for _ in range(6):  # back to the plain room: Escape steps back one surface at a time
                    if not page.locator("[data-testid=machine-view-leave], [data-testid=workshop-settings]").count():
                        break
                    page.keyboard.press("Escape")
                    page.wait_for_timeout(300)
                if state == "room panel":
                    w.select(mill)
                elif state == "settings":
                    page.focus("[data-testid=workshop-page]")
                    page.keyboard.press("s")
                    page.wait_for_timeout(600)
                elif state == "machine view":
                    w.select(mill)
                    page.click("[data-testid=item-machine-view]")
                    page.wait_for_timeout(1500)
                else:
                    page.evaluate("id => window.__workshop.open_control_screen(id)", mill)
                    page.wait_for_timeout(1500)
                found = page.evaluate(SCAN)
                size = f"{width}x{height} at {scale}% {mode or 'normal'} ({state})"
                w.check(not found["escaped"], "every control is inside the window or in a scrolling area", size=size, escaped=found["escaped"][:6])
                w.check(not found["silent"], "every disabled button says why", size=size, silent=found["silent"][:6])
            for _ in range(6):  # close the dock, the machine view and any panel, one step per press
                page.keyboard.press("Escape")
                page.wait_for_timeout(250)
    page.set_viewport_size({"width": 1280, "height": 800})
    for key in ("high_contrast", "reduced_motion"):
        if page.locator(f"[data-testid=setting-{key}]").count():
            page.set_checked(f"[data-testid=setting-{key}]", False)
    if not page.locator("[data-testid=setting-interface-scale]").count():
        page.click("[data-testid=workshop-settings-toggle]")
    page.select_option("[data-testid=setting-interface-scale]", "100")
    w.errors[:] = [e for e in w.errors if "/state" not in e and "ERR_FAILED" not in e]
