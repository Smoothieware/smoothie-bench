"""Desktop 3-axis mill: moving T-slot table under a fixed gantry, ball screws, 800 W spindle and open control box."""
import parts as p
from models import mill_frame as m
from models.common import merge

ACCENT = p.RED
TABLE_Z = -100.0


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=32, body_height=130)
    frame = m.bed_frame(TABLE_Z, 300, 300, 300, ACCENT)
    frame += m.columns(-80, 380, 62, TABLE_Z - 110, 245)
    frame += m.beam(-80, 380, 74, 150)
    frame += m.control_box((60, 0, TABLE_Z - 290), screen=False) + m.front_panel(TABLE_Z, 300, 300, ["VACUUM", "COOLANT", "LIGHT", "SPINDLE"])
    frame += m.vfd((250, 0, TABLE_Z - 290))
    visuals = {"frame": frame, "y_carriage": m.moving_table(TABLE_Z, 300, 300), "x_gantry": m.x_carriage(74, 150),
               "z_slide": m.z_slide(spindle, accent=ACCENT)}
    return merge(definition, visuals)
