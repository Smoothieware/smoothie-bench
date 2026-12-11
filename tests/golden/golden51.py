"""Golden scenario 51: a file on the board's card can be opened in the control app's editor, changed, saved over itself and read back."""


def run(w) -> None:
    wanted = ["plotter_corexy_400"]
    w.order(wanted)
    w.open_parcels()
    machine = w.item(wanted[0])
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the plotter to run", lambda: w.session(), 600)
    w.connect_control()
    w.page.click("[data-testid^=add-sample-]", timeout=120000)
    w.page.click("[data-testid^=edit-]", timeout=120000)
    text = w.page.input_value("[data-testid=control-editor-text]")
    w.check(len(text) > 10, "the editor shows the file's text", length=len(text))
    w.page.fill("[data-testid=control-editor-text]", "; edited in the workshop\n" + text)
    w.page.click("[data-testid=control-editor-save]")
    w.page.wait_for_timeout(1500)
    w.page.click("[data-testid=control-editor-close]")
    w.page.click("[data-testid^=edit-]")
    again = w.page.input_value("[data-testid=control-editor-text]")
    w.check(again.startswith("; edited in the workshop"), "the saved change is read back from the card", head=again[:40])
