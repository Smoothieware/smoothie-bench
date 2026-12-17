"""Golden scenario 112: the browser is closed completely and started again on the same profile. The laptop's windows and an unsaved program
come back, the program can still be saved, and nothing was written or started by coming back. Real simulated firmware."""
import os

from laptop_steps import Traffic, card_bytes, card_names, open_laptop, switch_on, windows
from run import GPU_GL_ARGS
from workshop import Workshop

STATUS = "[data-testid=control-editor-status]"


def run(w) -> None:
    w.order(["plotter_a3"])
    w.open_parcels()
    board = switch_on(w, w.item("plotter_a3"))
    laptop = w.item("laptop")
    program = w.folder / "restart.gcode"
    program.write_text("G91\nG1 X5 F600\nG90\n")
    browsers = w.page.context.browser.browser_type
    chromium = os.environ.get("CHROMIUM", "/usr/bin/chromium-browser")

    def browser():
        """A browser of its own, with the profile it had before."""
        context = browsers.launch_persistent_context(str(w.folder / "profile"), executable_path=chromium, headless=True, viewport={"width": 1280, "height": 800},
                                                     args=os.environ.get("GOLDEN_GL_ARGS", GPU_GL_ARGS).split())
        page = context.pages[0] if context.pages else context.new_page()
        traffic = Traffic(page)
        own = Workshop(page, w.api_url, w.ui_url, w.folder)
        open_laptop(own, laptop)
        return context, page, own, traffic

    context, page, own, traffic = browser()
    own.connect_control()
    with page.expect_file_chooser() as chooser:
        page.click("[data-testid=control-import]")
    chooser.value.set_files(str(program))
    page.wait_for_selector("[data-testid=control-editor-text]")
    edited = "G91\nG1 X7 F600\nG90\n"
    page.fill("[data-testid=control-editor-text]", edited)
    w.wait("the edit to be kept", lambda: "Draft saved locally" in page.inner_text(STATUS), 30)
    page.wait_for_timeout(1500)
    before = windows(own)
    w.check(traffic.writes == [] and traffic.starts() == [], "nothing is on the card yet", windows=before)
    context.close()

    context, page, own, traffic = browser()
    try:
        w.wait("the windows to come back", lambda: len(windows(own)) == len(before), 60)
        page.wait_for_timeout(4000)
        w.check([(r["id"], r["box"]) for r in windows(own)] == [(r["id"], r["box"]) for r in before], "the desktop came back after the restart", after=windows(own))
        w.check(traffic.writes == [] and traffic.starts() == [] and all(line.strip() in ("?", "") for _, line in traffic.lines), "coming back sent no command")
        if page.locator("[data-testid=control-editor-text]").count() == 0:
            page.locator("[data-testid=control-drafts] button", has_text="restart.gcode").first.click()
        w.wait("the draft to open", lambda: page.locator(STATUS).count() and "restart.gcode" in page.inner_text(STATUS), 60)
        w.check(page.input_value("[data-testid=control-editor-text]") == edited, "the unsaved edit came back after the restart")
        w.check("restart.gcode" not in card_names(w, board), "the card does not have it yet")
        page.click("[data-testid=control-editor-save]")
        w.wait("the program to reach the card", lambda: "restart.gcode" in card_names(w, board), 120)
        w.check(card_bytes(w, board, "restart.gcode") == edited.encode() and traffic.starts() == [], "the card holds exactly the recovered program and nothing started")
        page.screenshot(path=str(w.folder / "after-restart.png"))
        w.check(own.errors == [], "no errors in the restarted browser", errors=own.errors)
    finally:
        context.close()
