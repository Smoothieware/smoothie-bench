"""Golden scenario 4: a pen plotter, a pad of paper and a felt marker; draw two lines."""

import math

# The A4 pad is 5 mm thick: the pen draws at Z5 and travels at Z15.
DRAW = "G21\nG90\nG0 Z15\nG0 X150 Y150 F6000\nG1 Z5 F600\nG1 X200 Y150 F3000\nG1 X200 Y180\nG0 Z15\nG0 X100 Y100\nM400\n"

def run(w) -> None:
    paper = next(e["id"] for e in w.catalogue if e["name"] == "Paper A4 pad")
    pen = next(e["id"] for e in w.catalogue if e["name"] == "Felt marker")
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(["plotter_corexy_400", paper, pen])
    w.open_parcels()
    plotter, sheet, marker = (w.item(i) for i in ["plotter_corexy_400", paper, pen])
    w.put_on(sheet, plotter)
    w.put_on(marker, plotter)
    w.select(plotter)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the paper on the table", w.pieces)[0]
    w.check(piece["materials_present"] == ["paper"], "the pad is paper", materials=piece["materials_present"])
    w.wait("the marker in the holder", lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["active_tool"] == "marker_felt_2")
    w.connect_control()
    w.home()
    w.run_program("draw.gcode", DRAW, 5)
    w.page.wait_for_timeout(20000)
    w.steady("the drawing to finish", lambda: w.page.inner_text("[data-testid=control-position]"), quiet_s=40, timeout_s=900)
    layer = w.get(f"/sessions/{w.session()}/workpieces/{piece['id']}/layers/plotter?sheet=0")
    strokes = layer["strokes"]
    length = sum(math.dist(a, b) for s in strokes for a, b in zip(s["points"], s["points"][1:]))
    points = [p for s in strokes for p in s["points"]]
    origin = piece["origin_in_machine_mm"]
    low = [min(p[i] for p in points) + origin[i] for i in (0, 1)]
    high = [max(p[i] for p in points) + origin[i] for i in (0, 1)]
    w.check(bool(strokes) and all(s["color"] == [25, 25, 25] for s in strokes), "the strokes are in the marker's ink", strokes=len(strokes), colors=[s["color"] for s in strokes], length=length, bounds=[low, high])
    # 50 mm along X, then 30 mm along Y; the travels with the pen up must leave nothing.
    w.check(75 < length < 85, "only the two lines were drawn", length_mm=length)
    w.check(math.dist(low, [150, 150]) < 0.5 and math.dist(high, [200, 180]) < 0.5, "the lines are where the program put them", low=low, high=high)
    w.screenshot("control")
    w.close_computer()
    w.select(plotter)
    w.screenshot("plotter")
    # The snap build of Chromium writes every download as an empty file, so the picture is read from the page.
    w.page.evaluate("""() => {
        const make = URL.createObjectURL.bind(URL);
        URL.createObjectURL = blob => { if (blob.type === 'image/png') window.__drawing = blob; return make(blob); };
    }""")
    with w.page.expect_download(timeout=180_000) as saved:
        w.page.click("[data-testid=save-drawing]")
    picture = w.page.evaluate("""async () => {
        const bitmap = await createImageBitmap(window.__drawing);
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const paint = canvas.getContext('2d');
        paint.drawImage(bitmap, 0, 0);
        const pixels = paint.getImageData(0, 0, bitmap.width, bitmap.height).data;
        let ink = 0;
        for (let i = 0; i < pixels.length; i += 4) if (pixels[i] < 100) ink++;
        return { bytes: window.__drawing.size, width: bitmap.width, height: bitmap.height, ink };
    }""")
    # 80 mm of line at 10 px/mm, a few pixels wide.
    w.check(picture["ink"] > 1000 and picture["width"] >= 2000, "the drawing is saved as a picture with the ink on it",
            name=saved.value.suggested_filename, **picture)
    codes = [x.get("code") for x in w.get(f"/sessions/{w.session()}/state").get("warnings", [])]
    w.check(True, "simulator warnings", codes=codes)
    drawn = lambda: sum(math.dist(a, b) for s in w.get(f"/sessions/{w.session()}/workpieces/{piece['id']}/layers/plotter?sheet=0")["strokes"]
                        for a, b in zip(s["points"], s["points"][1:]))
    before = drawn()
    w.connect_control()
    w.send("G90")
    w.send("G0 Z15")
    w.send("G0 X100 Y100 F6000", 5000)
    w.send("G1 Z5 F600", 5000)
    announced_before = int(w.page.get_attribute("[data-testid=hud-notice]", "data-notice-count") or 0)
    w.page.click("[data-testid=add-sample-draw-house\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-draw-house\\.gcode]", timeout=120000)
    w.wait("the house to be drawn", lambda: drawn() - before > 100, 900)
    # The notice fades, so catch it as soon as the file ends rather than after the quiet wait.
    w.wait("a new notice for the end of the played house file", lambda: int(w.page.get_attribute("[data-testid=hud-notice]", "data-notice-count") or 0) > announced_before and "ended" in w.page.inner_text("[data-testid=hud-notice]"), 900)
    w.check(True, "the overlay announces the end of a played file", notice=w.page.inner_text("[data-testid=hud-notice]"))
    added = w.steady("the house to finish", drawn, quiet_s=40, timeout_s=900) - before
    # A 20 mm square (80 mm) and a roof of two 14.14 mm lines.
    w.check(104 < added < 113, "the house example draws only its lines", added_mm=added)
