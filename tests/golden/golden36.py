"""Golden scenario 36: round bar stock put on a mill becomes a cylinder in the simulator, not a block."""
import math


def run(w) -> None:
    stock_id = next(e["id"] for e in w.catalogue
                    if e["size_mm"] == [25, 25, 100] and e["name"].startswith("Aluminium") and "round bar" in e["name"])
    wanted = ["mill_desktop_3axis", stock_id]
    w.order(wanted)
    w.open_parcels()
    mill, stock = (w.item(i) for i in wanted)
    w.put_on(stock, mill)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece", w.pieces)[0]
    volume = piece["volume_mm3"]
    expected = math.pi * 12.5 ** 2 * 100
    w.screenshot("round-bar")
    w.check(abs(volume - expected) < 0.02 * expected, "the workpiece has a cylinder's volume", volume=volume, expected=expected)
