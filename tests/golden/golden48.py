"""Golden scenario 48: tube stock put on a mill becomes a hollow cylinder in the simulator."""
import math


def run(w) -> None:
    stock_id = next(e["id"] for e in w.catalogue
                    if e["size_mm"] == [25, 25, 100] and e["name"].startswith("Aluminium") and "tube 25 x 19" in e["name"])
    wanted = ["mill_desktop_3axis", stock_id]
    w.order(wanted)
    w.open_parcels()
    mill, stock = (w.item(i) for i in wanted)
    w.put_on(stock, mill)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece", w.pieces)[0]
    volume = piece["volume_mm3"]
    expected = math.pi * (12.5 ** 2 - 9.5 ** 2) * 100
    # The 0.1 mm grid shaves each curved wall by about 0.09 mm (round bar reads 1.4% low); a tube has two walls.
    w.screenshot("tube")
    w.check(abs(volume - expected) < 0.08 * expected, "the workpiece has a tube's volume", volume=volume, expected=expected)
