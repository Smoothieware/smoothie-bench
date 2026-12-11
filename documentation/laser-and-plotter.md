# Laser and pen plotter

Both processes are synthetic development models. They are not evidence about any real laser, pen or material, and they give no safety guarantee.

Burnt-away material changes the part's shape. On the simulation page, the "Pen drawing" checkbox draws the strokes on the workpiece as one-pixel lines (pen width is not shown; this display was checked once in a headless browser against a running plotter). Pen strokes are not in camera renders, and the stored laser energy is not shown anywhere. The strokes of a sheet can be fetched with `GET /api/v1/sessions/{session}/workpieces/{workpiece}/layers/plotter?sheet=0`, as JSON or with `&format=svg` as an SVG in millimetres.

## Laser

While the machine's laser fires, the simulator stores the energy in the workpiece's dose layer and removes material under the beam once the accumulated dose passes the cut threshold of the material's category. Metals are never removed. Several passes accumulate.

Warnings: `LASER_NO_MATERIAL` (beam on with nothing below), `LASER_OUT_OF_FOCUS` (spot more than 50 percent wider than at focus), `LASER_OVERPOWER_STATIONARY` (more than half power held on one spot for over 1 s), `LASER_ON_DURING_RAPID` (beam on during a rapid move).

A test with the real firmware moves the CoreXY laser template with the beam on over plywood and checks that material is removed. Laser focus and warnings have no live-firmware test.

Limits: the beam is vertical in the part frame; only the first laser of a machine is simulated; responses are synthetic values by material category unless a material in the library sets its own ("Own laser response"). A response may set a cut-width factor (`kerf_factor`, default 1): with a laser head and a stock, the head's detail line reports the expected cut width `kerf_mm` as spot diameter times that factor. The value is advisory and does not change the simulated cut. `LASER_PWM_MISMATCH` is never raised: the bench starts a new motion segment at every power change, so duty cannot change within one.

## Pen plotter

The `plotter_corexy_400` machine template is a CoreXY plotter whose Z raises and lowers the sheet; a test with the real firmware draws on it and downloads the strokes. Load a pen tool (built in: `pen_black_05`, `pen_red_05`) on a mount. The top face of the workpiece is the sheet. The pen draws while its tip is at or below the sheet (0.05 mm tolerance), so a Z axis or a pen lift mapped to Z drives it. A different pen starts a new stroke.

Warnings: `PLOT_PEN_DOWN_RAPID` (drawing faster than 100 mm/s), `PLOT_PAPER_TEAR` (faster than 200 mm/s), `PLOT_OFF_SHEET`, `PLOT_PEN_DRY`. A pen with an `ink_capacity_mm2` in the tool library stops drawing once it has inked that area (a segment that crosses the limit is still drawn whole); the built-in pens never run dry.

A pen can also be lifted by an actuator. A servo with `purpose = "pen_lift"` and `pen_down_range_deg = [low, high]` puts the pen down while its angle is in that range (an unpowered servo holds the pen up); a relay with `purpose = "pen_solenoid"` puts it down while on, and a generated board configuration switches it with `M42`/`M43`. The Z height is then ignored. The `plotter_a3` template is a 420 x 297 mm CoreXY plotter with such a servo: `M280 S3` lowers the pen and `M280 S7.5` lifts it (checked with a test on the real firmware). A relay solenoid pen switched by `M3` and `M5` is checked on the real firmware too.

A machine definition can give the plotter a sheet of its own ("Plotter sheet" on the machine builder overview; `[plot_sheet]` with `origin_mm`, `size_mm` and optionally `max_feed_mm_s`, in the part frame). Its edges then decide `PLOT_OFF_SHEET` and its feed limit `PLOT_PAPER_TEAR`; strokes are still recorded on the workpiece, at its top face.

## Laser dose map

The "Laser marks" checkbox (API: `?view=mark`) shows how far each spot has darkened: nothing below the marking threshold of the stock material's category, rising to fully charred where removal begins. The whole map uses the stock material; the thresholds are built-in synthetic values.

`GET /api/v1/sessions/:id/workpieces/:wid/layers/dose?mip=k` returns the accumulated incident dose as an `SBHF` height field whose `top` layer holds J/mm², covering the dosed tiles, with `2^k` cells per sample side (the largest dose of the block) and at most 1024 samples a side. The "Laser dose" checkbox on the simulation page draws the dosed samples at the top of the stock. `region=x0,y0,x1,y1` (part frame, mm) limits the answer to the cells inside, and the display was checked once in a headless browser against a running laser.

## Removing a cut-out piece

A cut-out stays in place after a through cut unless the laser's "Pieces cut free" setting is "Fall away" (`fall_policy = "remove"`): then, at the next move with the beam off, every body of the workpiece except the largest is removed. By hand, open "Remove a cut-out piece" in the simulation page's workpiece panel, enter a point inside the piece (workpiece frame, mm) and press "Remove piece".

`POST /api/v1/sessions/{id}/workpieces/{wid}/remove_body` with `{"seed_mm":[x,y,z]}` (a point inside the piece, in the workpiece frame) removes the whole connected body of material around that point.

## Marked surface colour

A laser response has `char_color_srgb`, the sRGB colour a fully marked surface reaches (spec 05 5.6.2). It is optional in a saved material and defaults per material category (dark brown for wood, near white for plastic). The mark view returns the darkening fraction; the colour is stored with the response for display.
