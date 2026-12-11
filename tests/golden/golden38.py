"""Golden scenario 38: the computer's feeds and speeds calculator and notes pad; notes survive a page reload."""


def run(w) -> None:
    w.computer("feeds")
    result = w.page.locator("[data-testid=feeds-result]")
    result.wait_for(timeout=60_000)
    # 100 m/min on a 6 mm cutter: 100000 / (pi * 6) = 5305 rpm; two flutes at 0.05 mm: 531 mm/min.
    text = result.inner_text()
    w.check("5305" in text.replace(",", "").replace(" rpm", "") and "53" in text, "the calculator gives speed and feed", text=text)
    w.screenshot("feeds")
    # The open window covers the desktop icons; closing the computer and opening the other app is what a player can always do.
    w.close_computer()
    w.computer("notes")
    w.page.fill("[data-testid=notes-text]", "oak: slow down")
    w.page.wait_for_timeout(1000)
    w.screenshot("notes")
    w.close_computer()
    w.page.reload()
    w.page.wait_for_selector("[data-testid=workshop-page]", timeout=300_000)
    w.computer("notes")
    kept = w.page.input_value("[data-testid=notes-text]")
    w.check(kept == "oak: slow down", "the note is kept across a reload", kept=kept)
