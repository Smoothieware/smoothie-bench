"""Golden scenario 67: a job file on the board's SD card is selected and started from the embedded control screen, and the machine runs it."""
import urllib.request

from golden63 import _wait_for_board_socket
from workshop import emit

JOB = "G91\nG0 X10\nG0 X10\nG0 X10\nG90\n"


def run(w) -> None:
    w.order(["plotter_a3"])
    w.open_parcels()
    plotter = w.item("plotter_a3")
    w.select(plotter)
    w.page.click("[data-testid=item-power]")
    w.wait("the plotter to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    board = w.get("/boards")["items"][0]["definition"]["board_id"]
    request = urllib.request.Request(f"{w.api_url}/boards/{board}/sd/files/job.gcode", data=JOB.encode(), method="PUT")
    urllib.request.urlopen(request).close()
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", plotter)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    body = lambda: frame.locator("body").inner_text()
    w.wait("the screen to read the position", lambda: "0 mm" in body(), 180)

    def dump(step):
        emit("progress", step=step, text=body()[:600], buttons=frame.locator("button").all_inner_texts()[:12])

    frame.get_by_text("Files", exact=True).first.click()
    w.page.wait_for_timeout(2000)
    frame.get_by_text("Refresh files", exact=True).first.click()
    w.page.wait_for_timeout(8000)
    dump("listing")
    frame.get_by_text("/sd/job.gcode", exact=True).first.dispatch_event("click")
    w.page.wait_for_timeout(1500)
    frame.get_by_text("Select highlighted file", exact=True).first.dispatch_event("click")
    w.page.wait_for_timeout(4000)
    dump("selected")
    w.screenshot("probe-selected")
    frame.get_by_text("Review selected job", exact=True).first.dispatch_event("click")
    w.page.wait_for_timeout(4000)
    dump("review")
    tip = lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"]
    before = tip()
    import hashlib
    shot = lambda: hashlib.sha1(w.page.locator("canvas").first.screenshot()).hexdigest()
    pic_before = shot()
    frame.get_by_text("Start", exact=True).first.dispatch_event("click")
    w.page.wait_for_timeout(3000)
    dump("started")
    w.wait("the machine to run the job (three 10 mm moves in X)", lambda: abs(tip()[0] - (before[0] + 30)) < 0.5, 600)
    w.check(True, "a job started from the embedded control screen ran on the machine", before=before, after=tip())
    w.page.wait_for_timeout(1500)
    pic_after = shot()
    w.check(pic_before != pic_after, "the rendered 3D scene changed after the job moved the machine", before=pic_before[:10], after=pic_after[:10])
    w.screenshot("control-dock-job-3d")
