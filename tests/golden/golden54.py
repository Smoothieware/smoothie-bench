"""Golden scenario 54: a coolant tank is filled from a bottle of concentrate."""


def run(w) -> None:
    w.order(["coolant_gear_flood_coolant_tank_and_pump", "fluids_coolant_concentrate"])
    w.open_parcels()
    w.select(w.item("coolant_gear_flood_coolant_tank_and_pump"))
    w.page.click("[data-testid=fill-coolant]")
    w.wait("the tank to be full", lambda: "Coolant: 100 %" in w.page.inner_text("[data-testid=workshop-item-panel]"), 120)
    w.check(True, "the tank is filled")
