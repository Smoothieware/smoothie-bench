"""Golden scenario 52: the room light can follow the clock or stay at night; the choice survives a reload and the canvas gets darker."""


def run(w) -> None:
    def brightness() -> float:
        # Mean of the canvas pixels, read back from a downscaled copy of the room's own photo (the canvas keeps no
        # drawn frame between frames, so it is drawn and read in one go).
        return w.page.evaluate("""async () => {
            const canvas = new Image(); canvas.src = window.__workshop.photo(); await canvas.decode();
            const small = document.createElement('canvas'); small.width = 16; small.height = 16;
            const context = small.getContext('2d'); context.drawImage(canvas, 0, 0, 16, 16);
            const data = context.getImageData(0, 0, 16, 16).data;
            let total = 0; for (let i = 0; i < data.length; i += 4) total += data[i] + data[i + 1] + data[i + 2];
            return total / (data.length / 4) / 3;
        }""")
    w.page.click("[data-testid=workshop-settings-toggle]")
    w.page.select_option("[data-testid=setting-daylight]", "day")
    w.page.wait_for_timeout(1500)
    day = brightness()
    w.page.select_option("[data-testid=setting-daylight]", "night")
    w.page.wait_for_timeout(1500)
    night = brightness()
    w.check(night < day, "night is darker than day on the canvas", day=day, night=night)
    w.page.reload()
    w.page.wait_for_function("() => window.__workshop !== undefined", timeout=300_000)
    w.page.click("[data-testid=workshop-settings-toggle]")
    chosen = w.page.input_value("[data-testid=setting-daylight]")
    w.check(chosen == "night", "the chosen light survives a reload", chosen=chosen)
    w.page.select_option("[data-testid=setting-daylight]", "clock")
