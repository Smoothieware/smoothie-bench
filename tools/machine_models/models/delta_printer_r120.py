"""Linear delta FDM printer: round glass-and-PEI bed, all-metal hot end on a flying effector, top spool holder."""
import math

import parts as p
from models import delta_frame

ACCENT = p.ORANGE


def build(definition: dict) -> dict:
    head = delta_frame.effector(ACCENT) + p.hotend((0, 0, 0))
    bed = p.cyl(112, 4, (0, 0, -10), p.ALU) + p.cyl(105, 3, (0, 0, -6.5), (0.8, 0.12, 0.01, 0.9), tag="glow:bed_heater")
    bed += p.cyl(100, 4, (0, 0, -2), p.PEI) + p.cyl(60, 0.2, (0, 0, 0.05), (0.36, 0.24, 0.03))
    for degrees in (30, 150, 270):
        a = math.radians(degrees)
        bed += p.box((12, 12, 5), (103 * math.cos(a), 103 * math.sin(a), -1), p.STEEL)
    top = delta_frame.TOP
    extra = p.extrusion("y", 150, (0, 30, top + 4), section=(20, 20))
    extra += p.box((8, 8, 40), (0, -25, top + 30), p.ALU_DARK) + p.cyl(5, 90, (22, -25, top + 108), p.STEEL, axis="x")
    extra += p.spool((20, -25, top + 108), axis="x", radius=95, width=62, color=p.BLUE, tag="spin:extruder")
    # Bowden extruder on the back tower and its tube down to the head.
    extra += p.motor((-52, 128, top - 66), shaft="y", direction=-1, length=34, pulley=False)
    extra += p.box((42, 18, 42), (-52, 118, top - 66), p.BLACK) + p.cyl(7, 10, (-46, 108, top - 62), p.BRASS, axis="y", tag="spin:extruder")
    path = [(-52, 108, top - 46), (-48, 70, top - 20), (-20, 35, top - 70), (-4, 10, top - 150)]
    extra += p.belt([(x, y, z) for x, y, z in path], width=4, thickness=4, color=p.WHITE, plane="x")
    return delta_frame.build(definition, ACCENT, head, bed, extra, ["BED", "LIGHT", "FAN"])
