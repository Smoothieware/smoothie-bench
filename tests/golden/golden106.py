"""Inject a committed-but-unsynchronized response after a real powered stock undo."""


def run(w):
    page = w.page
    material = "stock_aluminum_6061_block_100_x_100_x_20"
    w.order(["mill_desktop_3axis", material])
    w.open_parcels()
    mill, stock = w.item("mill_desktop_3axis"), w.item(material)
    w.put_on(stock, mill)
    w.select(mill)
    page.click("[data-testid=item-power]")
    before = w.wait("the stock", w.pieces)[0]["origin_in_machine_mm"][0]
    w.select(mill)
    shift = f"[data-testid=place-x-plus-{stock}]"
    page.click(shift)
    w.wait("shifted stock", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before - 10) < 1e-6, 30)
    page.wait_for_selector("[data-testid=workshop-undo]:enabled", state="attached")
    writes = []
    page.on("request", lambda r: writes.append(r.url) if r.method == "POST" and r.url.endswith(("/commands", "/undo")) else None)
    revision = w.get("/workshops/default")["revision"]

    def inject(route):
        response = route.fetch()
        assert response.ok, response.text()
        route.fulfill(status=409, json=dict(code="workshop.committed_sync_failed",
                      message="History changed, but the simulator could not follow.", details={"revision": revision+1}))
    page.route("**/workshops/default/undo", inject)
    page.click("[data-testid=workshop-undo]")
    w.wait("committed failure shown", lambda: "History changed" in page.inner_text("body"), 12)
    page.wait_for_timeout(800)
    w.select(mill)
    page.click(shift)
    w.wait("blocked until reconciled", lambda: "out of sync" in page.inner_text("body"), 12)
    w.screenshot("blocked")
    current = w.get("/workshops/default")
    w.check(len(writes) == 1 and writes[0].endswith("/undo") and current["revision"] == revision+1
            and abs(w.pieces()[0]["origin_in_machine_mm"][0] - before) < 1e-6,
            "committed undo read back without replay or further nudge", writes=writes, revision=current["revision"])
    # Chromium reports the deliberately injected HTTP conflict once.
    expected = [e for e in w.errors if "status of 409" in e]
    assert len(expected) <= 1, expected
    for error in expected:
        w.errors.remove(error)
