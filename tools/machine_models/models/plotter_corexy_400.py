"""Open CoreXY pen plotter: paper held by magnets on a flat bed, servo pen lift with a fineliner, pen rack."""
import parts as p
from models import corexy_frame as f

TRAVEL = (400.0, 400.0)
ACCENT = p.BLUE


def pen_head(color: tuple = (0.02, 0.02, 0.3)) -> list:
    out = p.cyl(0.4, 3, (0, -20, 1.5), p.BLACK) + p.cyl(1.6, 5, (0, -20, 5.5), p.STEEL) + p.cyl(5, 80, (0, -20, 48), color)
    out += p.cyl(5.6, 16, (0, -20, 96), p.BLACK) + p.box((18, 16, 12), (0, -17, 40), p.ALU) + p.box((18, 16, 12), (0, -17, 76), p.ALU)
    out += p.box((23, 12, 24), (20, -10, 66), (0.02, 0.1, 0.4)) + p.cyl(3, 6, (20, -18, 72), p.WHITE, axis="y", tag="spin:pen_lift")
    out += p.box((24, 2, 4), (11, -20, 72), p.WHITE) + p.screws([(sx * 6, -25.5, z) for sx in (-1, 1) for z in (40, 76)], axis="y")
    return out


def plate(travel: tuple) -> list:
    wide, deep = travel
    out = p.box((wide + 30, deep + 30, 8), (wide / 2, deep / 2, -5), p.MDF)
    out += p.box((wide - 20, deep - 20, 0.6), (wide / 2, deep / 2, -0.7), p.WHITE)
    for x in (12, wide - 12):
        for y in (12, deep - 12):
            out += p.cyl(9, 5, (x, y, 2), p.STEEL)
    return out


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    bed = f.moving_platform(TRAVEL, plate(TRAVEL), ACCENT)
    # The pen rack sits on the frame's lower front rail (20 mm above bottom + 110), however deep the frame is.
    z_max = next(a["max"] for a in definition["axes"] if a["axis_id"] == "z")
    shelf = -max(300.0, z_max + 180.0) + 110 + 10 + 7
    extra = p.box((190, 34, 14), (wide / 2 + 120, -92, shelf), p.MDF)
    for i, color in enumerate((p.BLACK, p.RED, p.BLUE, (0.01, 0.3, 0.05), p.ORANGE, p.BRASS)):
        x = wide / 2 + 45 + i * 30
        extra += p.cyl(5, 80, (x, -92, shelf + 45), color) + p.cyl(5.6, 18, (x, -92, shelf + 94), color)
    return f.build(definition, TRAVEL, pen_head(), bed, extra, ACCENT, depth_below=300, enclosure=False, panel_buttons=["VACUUM", "LIGHT", "PEN", "PAUSE"])
