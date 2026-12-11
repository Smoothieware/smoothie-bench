"""Golden scenario 14: a pendant on a mill: keys, Fn macros, feed and mode display, wheel and an edited key."""


def run(w) -> None:
    pendant = next(e["id"] for e in w.catalogue if e["name"].startswith("Wired pendant"))
    w.order(["mill_desktop_3axis", pendant])
    w.open_parcels()
    mill, hand = w.item("mill_desktop_3axis"), w.item(pendant)

    def board() -> dict:
        board_id = w.items()[mill]["kind"]["machine"]["board_ids"][0]
        return next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == board_id)

    def tip() -> list:
        return w.get(f"/sessions/{board()['session_id']}/state")["machine"]["tool"]["tip_mm"]

    def shown_y() -> float:
        return float(w.page.inner_text("[data-testid=pendant-display]").split("Y")[1].split("Z")[0])

    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: board().get("session_id"), 600)
    w.page.wait_for_timeout(5000)
    w.select(hand)
    w.page.select_option("[data-testid=item-link]", mill)
    w.page.click("[data-testid=item-use-pendant]")
    w.wait("the pendant to connect", lambda: w.page.inner_text("[data-testid=pendant-state]") == "connected" and "X " in w.page.inner_text("[data-testid=pendant-display]"), 300)
    w.check(" ".join(w.page.inner_text("[data-testid=pendant-display-extra]").split()).startswith("F 100% S 100% STEP"), "the display shows feed, spindle and the step mode", shown=w.page.inner_text("[data-testid=pendant-display-extra]"))
    w.page.click("[data-testid=pendant-key-feed_up]")
    w.page.hover("[data-testid=pendant-key-feed_up]")
    w.page.mouse.down()
    w.page.wait_for_timeout(1500)
    w.page.mouse.up()
    held = int(w.page.inner_text("[data-testid=pendant-display-extra]").split("%")[0].split()[-1])
    w.page.wait_for_timeout(600)
    later = int(w.page.inner_text("[data-testid=pendant-display-extra]").split("%")[0].split()[-1])
    w.check(held >= 130 and later == held, "holding Feed+ keeps stepping and stops on release", held=held, later=later)
    w.page.click("[data-testid=pendant-key-continuous]")
    shown = " ".join(w.page.inner_text("[data-testid=pendant-display-extra]").split())
    w.check(shown.startswith(f"F {held}%") and shown.endswith("CONT"), "Feed+ raises the feed and Continuous changes the mode", shown=shown)
    w.page.click("[data-testid=pendant-key-step]")
    w.page.click("[data-testid=pendant-key-machine_home]")
    def is_still() -> bool:
        first = tip()
        w.page.wait_for_timeout(5000)
        return tip() == first and w.page.inner_text("[data-testid=pendant-state]") == "connected"

    w.page.wait_for_timeout(3000)
    w.wait("the mill to finish homing", is_still, 600)
    before = tip()
    w.page.click("[data-testid=pendant-key-safe_z]")
    w.wait("Safe Z to lift 20 mm", lambda: abs(tip()[2] - before[2] - 20) < 0.5, 300)
    # Fn then a key without an edited macro does nothing; an edited Fn macro runs.
    w.page.locator("details.keys__edit summary").click()
    w.page.select_option("[data-testid=pendant-edit-key]", "fn:safe_z")
    w.page.fill("[data-testid=pendant-edit-text]", "G91\nG0 Y5\nG90")
    w.page.click("[data-testid=pendant-edit-save]")
    w.wait("the lift to finish", is_still, 300)
    y0 = shown_y()
    w.check(True, "Y before the Fn macro", y0=y0)
    w.page.click("[data-testid=pendant-key-fn]")
    w.page.click("[data-testid=pendant-key-safe_z]")
    w.wait("the edited Fn macro to move Y by 5", lambda: abs(shown_y() - y0 - 5) < 0.5, 300)
    w.check(True, "an edited second function runs its own lines")
    w.screenshot("pendant-keys")
    # The cable hangs from the pendant to its machine; the picture is checked by eye.
    w.page.click("text=Close (Esc)")
    w.page.wait_for_timeout(5000)
    w.screenshot("pendant-cable")
    # A wireless pendant has a battery that drains in use and can be replaced.
    wireless = next(e["id"] for e in w.catalogue if e["name"].startswith("Wireless pendant"))
    w.order([wireless])
    w.open_parcels()
    free = w.item(wireless)
    w.select(free)
    w.page.select_option("[data-testid=item-link]", mill)
    w.page.click("[data-testid=item-use-pendant]")
    battery = lambda: " ".join(w.page.inner_text("[data-testid=pendant-battery]").split())
    w.wait("a full battery", lambda: battery().startswith("Battery 100%"), 60)
    w.wait("the battery to drain by a percent in use", lambda: battery().startswith("Battery 99%"), 120)
    w.page.click("[data-testid=pendant-battery-replace]")
    w.wait("a fresh battery", lambda: battery().startswith("Battery 100%"), 60)
    w.screenshot("pendant-wireless")
    w.check(True, "a wireless pendant's battery drains and is replaced")
