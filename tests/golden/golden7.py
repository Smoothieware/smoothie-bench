"""Golden scenario 7: reload the browser and restart the server in the middle of a milling job; the shop
comes back as it was, machines off, and the stock with the shape it had when it was last put away."""


def program(y: float, feed: int) -> str:
    return f"G21\nG90\nG0 Z5\nG0 X-8 Y{y}\nM3 S10000\nG4 S3\nG1 Z-1 F600\nG1 X60 F{feed}\nG0 Z5\nM5\n"


def run(w) -> None:
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    stock_id = "stock_aluminum_6061_block_100_x_100_x_20"
    wanted = [mill_id, "vise_machine_75_mm", stock_id, "endmill_3mm"]
    w.order(wanted)
    w.open_parcels()
    mill, vise, stock, tool = (w.item(i) for i in wanted)
    for part in (vise, stock, tool):
        w.put_on(part, mill)
    w.select(mill)
    w.page.select_option(f"[data-testid=hold-{stock}]", "vised")
    w.page.wait_for_timeout(1500)

    def power(on: bool) -> None:
        w.close_computer()
        w.select(mill)
        w.page.click("[data-testid=item-power]")
        w.wait("the mill to switch", lambda: w.items()[mill]["state"]["powered"] == on and bool(w.pieces() if w.session() else []) == on, 600)
        w.page.wait_for_timeout(5000)

    def exact() -> float:
        """The block's volume at full resolution; the optimized figure depends on which tiles are refined."""
        piece = w.pieces()[0]
        resolution = f"/sessions/{w.session()}/workpieces/{piece['id']}/resolution"
        w.put(resolution, {"mode": "full"})

        def refined() -> bool:
            stats = w.get(resolution)
            return stats["refine_queue"] == 0 and stats["refine_running"] == 0 and set(stats["level_histogram"]) == {"0"}

        w.wait("every tile to reach full resolution", refined, 900)
        volume = w.steady("the full resolution volume", lambda: round(w.pieces()[0]["volume_mm3"], 2), quiet_s=30, timeout_s=900)
        w.put(f"/sessions/{w.session()}/workpieces/{piece['id']}/resolution", {"mode": "optimized"})
        w.check(True, "piece", origin=piece["origin_in_machine_mm"], volume=volume)
        return volume

    def zero() -> None:
        piece = w.pieces()[0]
        corner_x, corner_y = piece["origin_in_machine_mm"][0], -piece["origin_in_machine_mm"][1] - 50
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

    power(True)
    zero()
    w.run_program("first.gcode", program(0, 600), 5)
    w.wait("the first cut to start", lambda: w.pieces()[0]["removed_mm3"] > 0, 600)
    w.steady("the first cut to finish", lambda: w.pieces()[0]["removed_mm3"])
    placed = w.pieces()[0]["origin_in_machine_mm"]
    cut = exact()
    # A 3 mm cutter 1 mm deep along the block leaves about 180 mm3 less than 100 x 100 x 20.
    w.check(100 < 200000 - cut < 260, "a first slot is in the block", removed_mm3=200000 - cut)
    power(False)
    power(True)
    back = exact()
    w.check(abs(back - cut) < 1, "switching off and on kept the slot", kept=cut, restored=back)

    zero()
    start = w.pieces()[0]["volume_mm3"]
    w.run_program("second.gcode", program(20, 20), 5)
    w.wait("the slow second cut to start", lambda: w.pieces()[0]["volume_mm3"] < start - 3, 900)
    heard = len(w.errors)
    w.page.reload()
    w.page.wait_for_timeout(8000)
    # A reload cuts requests off mid-flight, which the old page logs. Nothing else is forgiven.
    w.errors[heard:] = [text for text in w.errors[heard:] if "Failed to fetch" not in text]
    at_reload = w.pieces()[0]["volume_mm3"]
    w.wait("the job to keep cutting after the reload", lambda: w.pieces()[0]["volume_mm3"] < at_reload - 1, 600)
    w.check(w.items()[mill]["state"]["powered"], "the browser reload did not disturb the running job", volume=at_reload)

    def shop() -> dict:
        state = w.get("/workshops/default")
        return {"items": {k: (v["catalogue_id"], v["location"], v["state"]["hold"]) for k, v in state["items"].items()},
                "links": state["links"], "slots": [s["slot_id"] for s in state["slots"]]}

    before = shop()
    ui = w.page.url
    heard = len(w.errors)
    w.page.goto("about:blank")
    w.restart_server()
    # Leaving the page cuts its requests off mid-flight, which it logs. Nothing else is forgiven.
    w.errors[heard:] = [text for text in w.errors[heard:] if "Failed to fetch" not in text]
    w.page.goto(ui)
    w.page.wait_for_timeout(8000)
    after = shop()
    w.check(after == before, "the shop is as it was after a server restart", items=len(after["items"]), differences=[k for k in before["items"] if before["items"][k] != after["items"].get(k)])
    w.check(not any(i["state"]["powered"] for i in w.items().values() if i["catalogue_id"] == mill_id), "the machine came back switched off")
    w.screenshot("restarted")
    power(True)
    restored = exact()
    # The second job never ended: the simulator recovers it from its journal, so the block keeps the first
    # slot and at least the part of the second one that was cut before the browser reload.
    w.check(restored < cut - 1 and cut - restored < 260, "the interrupted job's cut survived the restart", before_second_job=cut, restored=restored)
    w.check(w.pieces()[0]["origin_in_machine_mm"] == placed, "the block is where it stood", origin=w.pieces()[0]["origin_in_machine_mm"])
    w.screenshot("restored")
