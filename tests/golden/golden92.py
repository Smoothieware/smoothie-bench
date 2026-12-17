"""Golden scenario 92: workshop polish row 7, a machine whose reads are slow or failing: while every machine-state read is delayed by
six seconds or refused, the room stays usable (settings open, Escape closes them), the reads in flight never exceed four, and once the
reads are healthy again they resume."""
import time


def run(w) -> None:
    page = w.page
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    w.order([mill_id])
    w.open_parcels()
    mill = w.item(mill_id)
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("the mill to be switched on", lambda: w.items()[mill]["state"]["powered"], 180)
    page.wait_for_timeout(4000)
    seen = {"started": 0, "in_flight": 0, "peak": 0, "mode": "slow"}

    def handler(route):
        seen["started"] += 1
        seen["in_flight"] += 1
        seen["peak"] = max(seen["peak"], seen["in_flight"])
        try:
            if seen["mode"] == "slow":
                time.sleep(0)  # the delay is page-side below, keeping the playwright thread free
                page.wait_for_timeout(6000)
                route.abort() if seen["started"] % 3 == 0 else route.continue_()
            else:
                route.continue_()
        finally:
            seen["in_flight"] -= 1

    page.route("**/sessions/*/state", handler)
    page.wait_for_timeout(15000)
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("s")
    page.wait_for_timeout(500)
    opened = page.locator("[data-testid=workshop-settings]").count()
    page.keyboard.press("Escape")
    page.wait_for_timeout(500)
    closed = page.locator("[data-testid=workshop-settings]").count()
    w.check((opened, closed) == (1, 0), "the room stays usable while machine reads are slow or refused", opened=opened, closed=closed)
    w.check(seen["peak"] <= 4, "no more than four machine reads in flight", peak=seen["peak"], started=seen["started"])
    seen["mode"] = "healthy"
    before = seen["started"]
    page.wait_for_timeout(8000)
    w.check(seen["started"] > before, "reads resume once the machine answers again", before=before, after=seen["started"])
    page.unroute("**/sessions/*/state")
    w.errors[:] = [e for e in w.errors if "state" in e and ("ERR_FAILED" in e or "Failed to load" in e) is False] if False else [e for e in w.errors if "/state" not in e and "ERR_FAILED" not in e]
    w.screenshot("slow-reads")
