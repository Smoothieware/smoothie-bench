"""A3 pen plotter: the CoreXY gantry over an aluminium-edged drawing board."""
import parts as p
from models import corexy_frame as f
from models.plotter_corexy_400 import pen_head, plate

TRAVEL = (420.0, 297.0)
ACCENT = p.ORANGE


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    board = plate(TRAVEL)
    for y in (-18, deep + 18):
        board += p.extrusion("x", wide + 36, (wide / 2, y, -8))
    bed = f.moving_platform(TRAVEL, board, ACCENT)
    return f.build(definition, TRAVEL, pen_head((0.4, 0.02, 0.02)), bed, [], ACCENT, depth_below=240, enclosure=False, panel_buttons=["VACUUM", "LIGHT", "PEN", "PAUSE"])
