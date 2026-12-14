"""5-axis head mill: the spindle swivels on a B yoke and A trunnion above a moving table."""
import parts as p
from models import mill_frame as m
from models.common import merge

ACCENT = (0.35, 0.05, 0.40)
TABLE_Z = -100.0


def build(definition: dict) -> dict:
    # B turns about Y through the link origin: a rotary drum behind the tool and a fork around it.
    b_head = p.cyl(34, 26, (0, 52, 60), p.ALU, axis="y") + p.box((120, 20, 26), (0, 40, 60), ACCENT)
    for side in (-1, 1):
        b_head += p.box((14, 56, 26), (side * 53, 8, 60), ACCENT) + p.box((14, 24, 76), (side * 53, 0, 28), ACCENT)
    b_head += p.motor((0, 66, 60), shaft="y", direction=-1, size=42, length=36, pulley=False)
    a_head = p.spindle((0, 0, m.TIP_Z), body_radius=26, body_height=90)
    for side in (-1, 1):
        a_head += p.cyl(14, 20, (side * 38, 0, 0), p.STEEL, axis="x") + p.box((14, 40, 40), (side * 28, 0, 28), p.ALU_DARK)
    a_head += p.motor((74, 0, 0), shaft="x", direction=-1, size=35, length=26, pulley=False)
    z = p.box((100, 14, 220), (0, 60, 150), p.ALU) + p.motor((0, 60, 300), shaft="z", direction=-1, size=56, length=56, pulley=False)
    z += p.box((70, 20, 90), (0, 56, 90), ACCENT) + p.cable_chain([(66, 66, 130), (66, 66, 290)])
    frame = m.bed_frame(TABLE_Z, 300, 300, 300, ACCENT)
    frame += m.columns(-90, 390, 74, TABLE_Z - 110, 260)
    frame += m.beam(-90, 390, 100, 170)
    frame += m.control_box((60, 0, TABLE_Z - 290), screen=False) + m.front_panel(TABLE_Z, 300, 300, ["VACUUM", "COOLANT", "LIGHT", "SPINDLE"]) + m.vfd((250, 0, TABLE_Z - 290))
    visuals = {"frame": frame, "y_carriage": m.moving_table(TABLE_Z, 300, 300), "x_gantry": m.x_carriage(100, 170),
               "z_slide": z, "b_head": b_head, "a_head": a_head}
    return merge(definition, visuals)
