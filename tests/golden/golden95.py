"""Golden scenario 95: workshop polish row 7 with different machine models: a mill, a printer and a laser or router run together; the reads of one are delayed by six
seconds and every third refused, the others are healthy. The healthy mill's reads keep their rhythm, no more than four reads are ever in
flight, and the faulty mill's reads resume when it answers again."""
import re


def run(w) -> None:
    page = w.page
    def first(*words):
        return next((e["id"] for e in w.catalogue if any(word in e["id"] for word in words)), None)

    wanted = [first("mill_desktop_3axis"), first("printer", "prusa"), first("laser", "router", "zing")]
    w.check(all(wanted) and len(set(wanted)) == 3, "three different machine models exist in the catalogue", wanted=wanted, ids=[e["id"] for e in w.catalogue][:80])
    for _ in range(2):  # three machines do not fit one bench
        page.click("[data-testid=workshop-add-right]")
        page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    mills = [i for i, v in w.items().items() if v["catalogue_id"] in wanted]
    w.check(len(mills) == 3, "three different machines were delivered", mills=len(mills))
    for mill in mills:
        w.select(mill)
        page.click("[data-testid=item-power]")
        w.wait("a mill to be switched on", lambda m=mill: w.items()[m]["state"]["powered"], 240)
    page.wait_for_timeout(4000)
    counts: dict[str, int] = {}
    state = {"in_flight": 0, "peak": 0, "slow": None, "faulty": True}

    def handler(route):
        session = re.search(r"/sessions/([^/]+)/state", route.request.url).group(1)
        counts[session] = counts.get(session, 0) + 1
        if state["slow"] is None:
            state["slow"] = session
        state["in_flight"] += 1
        state["peak"] = max(state["peak"], state["in_flight"])
        try:
            if state["faulty"] and session == state["slow"]:
                page.wait_for_timeout(6000)
                route.abort() if counts[session] % 3 == 0 else route.continue_()
            else:
                route.continue_()
        finally:
            state["in_flight"] -= 1

    page.route("**/sessions/*/state", handler)
    page.wait_for_timeout(20000)
    sessions = dict(counts)
    healthy = [c for s, c in sessions.items() if s != state["slow"]]
    w.check(all(c >= 6 for c in healthy), "every healthy machine keeps its rhythm", sessions=sessions)
    w.check(len(sessions) == 3, "all three machines are read", sessions=sessions)
    w.check(bool(healthy) and min(healthy) >= 6, "the healthy machine keeps its rhythm while the other is slow", sessions=sessions)
    w.check(state["peak"] <= 4, "no more than four reads in flight", peak=state["peak"])
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("s")
    page.wait_for_timeout(500)
    opened = page.locator("[data-testid=workshop-settings]").count()
    page.keyboard.press("Escape")
    page.wait_for_timeout(500)
    w.check((opened, page.locator("[data-testid=workshop-settings]").count()) == (1, 0), "the room stays usable meanwhile")
    state["faulty"] = False
    slow_before = counts.get(state["slow"], 0)
    page.wait_for_timeout(10000)
    w.check(counts.get(state["slow"], 0) > slow_before + 3, "the faulty machine's reads resume", before=slow_before, after=counts.get(state["slow"], 0))
    page.unroute("**/sessions/*/state")
    w.errors[:] = [e for e in w.errors if "/state" not in e and "ERR_FAILED" not in e]
    w.screenshot("three-models-slow-reads")
