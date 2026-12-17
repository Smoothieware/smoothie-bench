"""Lose a committed response, recover from the authoritative read, then restart the disposable server."""
def run(w):
    page = w.page
    w.order(["caliper_150"])
    w.open_parcels()
    item = w.item("caliper_150")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(2000)
    state = lambda: w.get("/workshops/default")
    revision = state()["revision"]
    writes = []
    def lose_body(route):
        writes.append(route.request.post_data_json)
        committed = route.fetch()
        assert committed.ok
        # Simulate a proxy losing the response body after a successful server write.
        route.fulfill(response=committed, json={})
    page.route("**/workshops/default/commands", lose_body)
    x, y, _ = w._canvas_xy(item)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(750, 400, steps=6)
    page.wait_for_timeout(250)
    preview = page.evaluate("window.__workshop.placement().hand.proposal")
    page.mouse.up()
    page.wait_for_selector("[data-testid=workshop-problem]", timeout=8000)
    page.wait_for_timeout(1200)
    current = state()
    target = preview["roots"][0][2]
    w.check(len(writes) == 1 and current["revision"] == revision + 1 and current["items"][item]["location"] == target,
            "one committed placement despite the missing response body", writes=writes, target=target)
    x, y, _ = w._canvas_xy(item)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + 25, y + 5)
    recovered = page.evaluate("window.__workshop.placement().hand.proposal")
    w.check(recovered["revision"] == current["revision"] and recovered["roots"][0][1] == target,
            "the next grip starts from the committed pose", revision=recovered["revision"])
    page.keyboard.press("Escape")
    page.mouse.up()
    page.goto("about:blank")
    w.restart_server()
    page.goto(w.ui_url + "/workshop")
    page.wait_for_function("() => !!window.__workshop")
    current = state()
    w.check(current["items"][item]["location"] == target and current["history"] == [None, None],
            "server restart preserves pose and clears volatile history", item=item, history=current["history"])
    for direction in ("undo", "redo"):
        assert page.locator(f"[data-testid=workshop-{direction}]").is_disabled()
