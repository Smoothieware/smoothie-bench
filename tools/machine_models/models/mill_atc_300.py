"""Tool-changing desktop mill: the 3-axis frame with an ER20 spindle on a power drawbar and a six-slot rack that rides
at the back of the table, plus the compressor tank that feeds the drawbar."""
import parts as p
from models import mill_frame as m
from models.common import merge

ACCENT = p.BLUE
TABLE_Z = -100.0


def rack() -> list:
    """Six forks on posts, each with a tool holder; slot x positions match the template's tool changer."""
    out = p.extrusion("x", 290, (150, -292, TABLE_Z + 12), section=(20, 24), color=p.ALU)
    for i in range(6):
        x = 40 + 44 * i
        out += p.box((30, 26, 5), (x, -285, TABLE_Z + 27), p.CHARCOAL) + p.cyl(11, 14, (x, -285, TABLE_Z + 37), p.STEEL)
        out += p.cyl(13, 4, (x, -285, TABLE_Z + 46), ACCENT) + p.cyl(1.5 + i * 0.5, 18, (x, -285, TABLE_Z + 57), p.ALU)
    return out


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=36, body_height=150)
    spindle += p.cyl(22, 34, (0, 0, 158), p.ALU_DARK) + p.cyl(6, 14, (0, 0, 182), p.BRASS) + p.cyl(3, 60, (18, 0, 200), p.BLUE)
    frame = m.bed_frame(TABLE_Z, 300, 300, 300, ACCENT)
    frame += m.columns(-80, 380, 62, TABLE_Z - 110, 245) + m.beam(-80, 380, 74, 150)
    frame += m.control_box((60, 0, TABLE_Z - 290), screen=False) + m.front_panel(TABLE_Z, 300, 300, ["VACUUM", "COOLANT", "LIGHT", "SPINDLE"]) + m.vfd((250, 0, TABLE_Z - 290))
    # Compressor tank on the floor beside the right column (feet bottom at TABLE_Z - 245), on two saddles, piped to the
    # drawbar valve on the column.
    tank_z = TABLE_Z - 245 + 10 + 45
    frame += p.cyl(45, 170, (490, 120, tank_z), p.RED, axis="y") + p.cyl(16, 6, (490, 32, tank_z), p.WHITE, axis="y")
    for y in (60, 180):
        frame += p.box((70, 20, 22), (490, y, TABLE_Z - 234), p.CHARCOAL)
    frame += p.belt([(490, 150, tank_z + 44), (470, 150, TABLE_Z - 140), (420, 150, TABLE_Z - 95)], width=4, thickness=4, color=p.BLACK)
    frame += p.box((40, 26, 34), (400, 150, TABLE_Z - 88), p.ALU, tag=None)
    visuals = {"frame": frame, "y_carriage": m.moving_table(TABLE_Z, 300, 300) + rack(), "x_gantry": m.x_carriage(74, 150),
               "z_slide": m.z_slide(spindle, accent=ACCENT)}
    return merge(definition, visuals)
