"""5-axis trunnion mill: spindle on XZ over a Y table carrying a tilting (A) and turning (C) trunnion."""
import parts as p
from models import mill_frame as m, trunnion as t
from models.common import merge

ACCENT = p.ORANGE


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=32, body_height=130)
    visuals = {"frame": t.frame(ACCENT), "y_carriage": t.y_carriage(ACCENT), "a_cradle": t.cradle(ACCENT), "c_table": t.c_table(),
               "x_gantry": m.x_carriage(74, 150), "z_slide": m.z_slide(spindle, accent=ACCENT)}
    return merge(definition, visuals)
