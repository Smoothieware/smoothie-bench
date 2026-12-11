"""Golden scenario 25: the A3 pen plotter is ordered, unpacked and powered on its own firmware."""


def run(w) -> None:
    w.order(["plotter_a3"])
    w.open_parcels()
    plotter = w.item("plotter_a3")
    w.select(plotter)
    w.page.click("[data-testid=item-power]")
    w.wait("the plotter to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.check(True, "the A3 plotter runs")
    w.screenshot("plotter-a3")
