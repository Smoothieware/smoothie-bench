"""Golden scenario 62: a thing carried by hand and dropped into the bin goes to the trash."""


def _find_bin(page, box) -> dict:
    """The wastebasket is the big near-black shape in the lower right of the room; the camera may rest a little differently from run to run."""
    import io
    from PIL import Image
    image = Image.open(io.BytesIO(page.screenshot(clip={"x": box["x"], "y": box["y"], "width": box["width"], "height": box["height"]}))).convert("L")
    width, height = image.size
    xs, ys = [], []
    for y in range(int(height * 0.6), height - 40, 4):
        for x in range(int(width * 0.55), width - 60, 4):
            if image.getpixel((x, y)) < 45:
                xs.append(x)
                ys.append(y)
    if len(xs) < 20:
        return {"x": 1030, "y": 700}
    xs.sort()
    ys.sort()
    return {"x": xs[len(xs) // 2], "y": ys[len(ys) // 2]}


def run(w) -> None:
    w.order(["caliper_150"])
    w.open_parcels()
    tool = w.item("caliper_150")
    page = w.page
    page.keyboard.press("Escape")
    page.wait_for_timeout(3000)
    start_x, start_y, box = w._canvas_xy(tool)
    bin_spot = _find_bin(page, box)
    page.mouse.move(start_x, start_y)
    page.mouse.down()
    page.mouse.move(start_x + 40, start_y + 40, steps=5)
    page.mouse.move(box["x"] + bin_spot["x"], box["y"] + bin_spot["y"], steps=25)
    page.wait_for_timeout(500)
    page.mouse.up()
    w.wait("the caliper in the trash", lambda: w.items()[tool]["location"] == "trash", 60)
    w.screenshot("bin-after-drop")
