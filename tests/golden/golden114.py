"""Golden scenario 114: Settings → Board emulation switches a running mill to the fast board and back; the control
app connects to the fast board and homes it."""


def board(w) -> dict:
    return next(b for b in w.get("/boards")["items"] if b.get("session_id"))


def run(w) -> None:
    page = w.page
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    w.order([mill_id])
    w.open_parcels()
    mill = w.item(mill_id)
    # Unpacking creates the machine and attaches its board in later requests; a switch pressed before that starts no board.
    w.wait("the mill to get its board", lambda: w.items()[mill]["kind"]["machine"]["board_ids"], 120)
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("the mill to run on the firmware", lambda: w.session() and board(w)["status"]["state"] == "running", 600)
    w.check(board(w)["status"].get("emulation") == "exact", "the board starts on the exact firmware",
            status=board(w)["status"])

    page.goto(w.ui_url + "/settings")
    page.select_option("[data-testid=board-emulation]", "fast")
    w.wait("the board to restart as a fast board",
           lambda: board(w)["status"].get("emulation") == "fast" and board(w)["status"]["state"] == "running", 120)
    w.check(w.items()[mill]["state"]["powered"], "the mill stays switched on across the restart")
    page.goto(w.ui_url + "/boards")
    label = page.locator(f"[data-testid=emulation-{board(w)['definition']['board_id']}]")
    label.wait_for()
    w.check("fast board" in label.inner_text(), "the boards table says fast board", text=label.inner_text())
    w.screenshot("boards-table-fast")

    page.goto(w.ui_url + "/workshop")
    page.wait_for_timeout(5000)
    w.connect_control()
    w.home()
    w.check(board(w)["status"].get("emulation") == "fast", "the fast board homed from the control app")
    w.screenshot("fast-board-homed")
    w.close_computer()

    page.goto(w.ui_url + "/settings")
    page.select_option("[data-testid=board-emulation]", "exact")
    w.wait("the board to return to the firmware",
           lambda: board(w)["status"].get("emulation") == "exact" and board(w)["status"]["state"] == "running", 180)
    w.check(page.input_value("[data-testid=board-emulation]") == "exact", "the setting shows exact again")
