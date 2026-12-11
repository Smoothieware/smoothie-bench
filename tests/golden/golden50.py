"""Golden scenario 50: the computer's calculator app answers a sum, keeps it in its log and refuses nonsense in words."""


def run(w) -> None:
    w.computer("calculator")
    w.page.fill("[data-testid=calculator-line]", "(2 + 3) * 4")
    w.check(w.page.inner_text("[data-testid=calculator-result]").strip() == "20", "the calculator answers (2 + 3) * 4 with 20")
    w.page.press("[data-testid=calculator-line]", "Enter")
    w.check("(2 + 3) * 4 = 20" in w.page.inner_text("[data-testid=calculator-log]"), "Enter keeps the sum in the log")
    w.page.fill("[data-testid=calculator-line]", "1 / 0")
    w.check(w.page.inner_text("[data-testid=calculator-result]").strip() == "Dividing by zero.", "a division by zero is refused in words")
    w.screenshot("calculator")
