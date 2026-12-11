"""Golden scenario 20: copy an empty bench, remove it again, and be told why a used bench stays."""


def run(w) -> None:
    def slots() -> list:
        return w.get("/workshops/default")["slots"]

    page = w.page
    page.click("[data-testid=bench-rename]")
    page.click("[data-testid=bench-copy]")
    w.wait("a copied bench", lambda: len(slots()) == 2, 120)
    w.check(True, "an empty copy of the bench is added")
    page.click("[data-testid=bench-rename]")
    page.click("[data-testid=bench-remove]")
    page.wait_for_timeout(5000)
    w.check(len(slots()) == 2, "a bench with the laptop on it is not removed", slots=len(slots()))
    w.screenshot("refused-removal")
    page.click("[data-testid=hud-dot-1]")
    page.wait_for_timeout(3000)
    page.click("[data-testid=bench-rename]")
    page.click("[data-testid=bench-remove]")
    w.wait("the empty bench to go", lambda: len(slots()) == 1, 120)
    page.wait_for_timeout(5000)
    w.check("Bench 1" in page.inner_text("nav[aria-label='Workshop navigation']"), "the view returns to the remaining bench")
    w.screenshot("after-removal")
    expected = [line for line in w.errors if "409" in line and "/commands" in line]
    w.check(len(expected) == 1, "the refused removal is the only console error", errors=w.errors)
    w.errors[:] = [line for line in w.errors if line not in expected]
