"""Hybrid additive and subtractive cell: trunnion table, spindle and a pellet-fed hot end side by side."""
import parts as p
from models import mill_frame as m, trunnion as t
from models.common import merge

ACCENT = (0.02, 0.30, 0.22)


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=22, body_height=140)
    printhead = p.hotend((40, 0, m.TIP_Z)) + p.box((34, 26, 44), (40, 8, 50), p.BLACK)
    printhead += p.motor((52, -10, 52), shaft="y", direction=1, size=36, length=24, pulley=False)
    printhead += p.cyl(9, 6, (36, -9, 52), p.BRASS, axis="y", tag="spin:extruder_1")
    printhead += p.box((60, 40, 10), (30, 22, 66), ACCENT)
    frame = t.frame(ACCENT)
    frame += p.box((20, 20, 330), (-130, 150, 80), p.ALU_DARK) + p.cyl(5, 90, (-175, 150, 235), p.STEEL, axis="x")
    frame += p.spool((-180, 150, 235), axis="x", radius=90, width=60, color=p.YELLOW, tag="spin:extruder_1")
    frame += p.belt([(-150, 120, 320), (0, 60, 360), (120, 40, 320)], width=3, thickness=3, color=p.WHITE, plane="y")
    visuals = {"frame": frame, "y_carriage": t.y_carriage(ACCENT), "a_cradle": t.cradle(ACCENT), "c_table": t.c_table(),
               "x_gantry": m.x_carriage(74, 150), "z_slide": m.z_slide(spindle + printhead, width=100, accent=ACCENT)}
    return merge(definition, visuals)
