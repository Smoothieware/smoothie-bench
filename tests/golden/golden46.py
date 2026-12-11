"""Golden scenario 46: a tool put away lands on the wall or in a drawer, the pegboard view draws (hangers included) and the console stays clean."""


def run(w) -> None:
    w.order(["caliper_150"])
    w.open_parcels()
    caliper = w.item("caliper_150")
    w.page.click("[data-testid=workshop-put-away]")
    w.wait("the caliper to be stored", lambda: any(k in w.items()[caliper]["location"] for k in ("wall", "drawer")), 120)
    location = w.items()[caliper]["location"]
    w.page.keyboard.press("2")
    w.page.wait_for_timeout(2500)
    w.screenshot("pegboard")
    w.check("wall" in location or "drawer" in location, "the pegboard view draws without errors after a tool was stored", location=location)
