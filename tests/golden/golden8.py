"""Golden scenario 8: the server stops in the middle of a job on one mill; the block is then machined on a
second mill and brought back. The first mill's recovered copy must not replace the newer shape."""
from golden7 import program


def run(w) -> None:
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    stock_id = "stock_aluminum_6061_block_100_x_100_x_20"
    wanted = [mill_id, mill_id, "vise_machine_75_mm", "vise_machine_75_mm", stock_id, "endmill_3mm", "endmill_3mm"]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()

    def all_of(catalogue_id: str) -> list:
        return sorted(i["item_id"] for i in w.items().values() if i["catalogue_id"] == catalogue_id)

    mills, vises, tools, stock = all_of(mill_id), all_of("vise_machine_75_mm"), all_of("endmill_3mm"), w.item(stock_id)
    w.check(len(mills) == len(vises) == len(tools) == 2, "two mills, vises and cutters", mills=mills)
    first, second = mills
    for mill, vise, tool in zip(mills, vises, tools):
        w.put_on(vise, mill)
        w.put_on(tool, mill)

    def load(mill: str) -> None:
        w.put_on(stock, mill)
        w.select(mill)
        w.page.select_option(f"[data-testid=hold-{stock}]", "vised")
        w.page.wait_for_timeout(1500)

    def unload(mill: str) -> None:
        w.close_computer()
        w.select(mill)
        w.page.click(f"[data-testid=takeoff-{stock}]")
        w.wait("the block to leave the mill", lambda: "on_machine" not in w.items()[stock]["location"])

    def power(mill: str, on: bool) -> None:
        w.close_computer()
        w.select(mill)
        w.page.click("[data-testid=item-power]")
        w.wait("the mill to switch", lambda: w.items()[mill]["state"]["powered"] == on and bool(w.pieces()) == on, 600)
        w.page.wait_for_timeout(8000)

    def exact() -> float:
        piece = w.pieces()[0]
        resolution = f"/sessions/{w.session()}/workpieces/{piece['id']}/resolution"
        w.put(resolution, {"mode": "full"})

        def refined() -> bool:
            stats = w.get(resolution)
            return stats["refine_queue"] == 0 and stats["refine_running"] == 0 and set(stats["level_histogram"]) == {"0"}

        w.wait("every tile to reach full resolution", refined, 900)
        volume = w.steady("the full resolution volume", lambda: round(w.pieces()[0]["volume_mm3"], 2), quiet_s=30, timeout_s=900)
        w.put(f"/sessions/{w.session()}/workpieces/{w.pieces()[0]['id']}/resolution", {"mode": "optimized"})
        return volume

    def zero(mill: str) -> None:
        w.select(mill)
        w.page.evaluate("() => window.__workshop.open_computer()")
        piece = w.pieces()[0]
        corner_x, corner_y = piece["origin_in_machine_mm"][0], -piece["origin_in_machine_mm"][1] - 50
        w.close_computer()
        laptop = w.item("laptop")
        w.select(laptop)
        w.page.select_option("[data-testid=item-link]", mill)
        w.connect_control()
        w.home()
        for line in ("G90", "G0 Z-30 F900", f"G0 X{corner_x:.2f} Y{corner_y:.2f} F3000", "M400"):
            w.send(line)
        w.settle()
        w.send("G10 L20 P1 X0 Y0")
        w.send("G0 Z-40 F600")
        w.settle()
        w.send("G10 L20 P1 Z0")
        w.settle()

    load(first)
    power(first, True)
    zero(first)
    w.run_program("slow.gcode", program(20, 20), 5)
    w.wait("the slow cut to start", lambda: w.pieces()[0]["removed_mm3"] > 3, 900)
    heard = len(w.errors)
    ui = w.page.url
    w.page.goto("about:blank")
    w.restart_server()
    w.errors[heard:] = [text for text in w.errors[heard:] if "Failed to fetch" not in text]
    w.page.goto(ui)
    w.page.wait_for_timeout(8000)

    unload(first)
    load(second)
    power(second, True)
    zero(second)
    w.run_program("slot.gcode", program(0, 600), 5)
    w.wait("the cut on the second mill to start", lambda: w.pieces()[0]["removed_mm3"] > 0, 600)
    w.steady("the cut on the second mill to finish", lambda: w.pieces()[0]["removed_mm3"])
    newer = exact()
    power(second, False)
    unload(second)
    load(first)
    power(first, True)
    back = exact()
    w.check(abs(back - newer) < 1, "the shape machined on the second mill wins over the first mill's recovered copy", newer=newer, on_first_mill=back)
    power(first, False)
    power(first, True)
    kept = exact()
    w.check(abs(kept - newer) < 1, "and it is still there after another power cycle", newer=newer, kept=kept)
    w.screenshot("moved")
