"""Delta router: a small spindle flying on the delta effector over a fixed round aluminium table."""
import math

import parts as p
from models import delta_frame

ACCENT = (0.02, 0.28, 0.12)


def build(definition: dict) -> dict:
    head = delta_frame.effector(ACCENT) + p.spindle((0, 0, 0), body_radius=22, body_height=85)
    bed = p.cyl(118, 12, (0, 0, -6), p.ALU)
    for y in (-60, -20, 20, 60):
        bed += p.box((2 * math.sqrt(118 ** 2 - y ** 2) - 16, 7, 0.6), (0, y, 0.2), p.BLACK)
    for degrees in (30, 150, 270):
        a = math.radians(degrees)
        bed += p.box((18, 18, 20), (112 * math.cos(a), 112 * math.sin(a), -10), p.ALU_DARK)
    top = delta_frame.TOP
    extra = p.box((60, 30, 40), (0, 95, top - 20), p.CHARCOAL)
    return delta_frame.build(definition, ACCENT, head, bed, extra, ["SPIN", "DUST", "LIGHT"])
