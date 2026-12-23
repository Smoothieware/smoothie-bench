"""Tool-changing desktop mill: the 3-axis frame with an ER20 spindle on a power drawbar and a six-slot rack that rides
at the back of the table, plus the compressor tank that feeds the drawbar."""
import parts as p
from models import mill_frame as m
from models.common import merge

ACCENT = p.BLUE
TABLE_Z = -100.0


def rack(slots: list) -> list:
    """Each fork enters the holder groove 46 mm above its programmed tip."""
    out = p.extrusion("x", 260, (150, -311, TABLE_Z + 12), section=(14, 24), color=p.ALU)
    for slot in slots:
        x, y, tip = slot["position_mm"]
        groove = tip + 46
        base = TABLE_Z + 24
        out += p.box((40, 10, groove + 2 - base), (x, -y - 26, (base + groove + 2) / 2), p.CHARCOAL)
        for side in (-1, 1):
            out += p.box((5, 37, 4), (x + side * 17, -y - 3, groove), ACCENT, tag="fork:drawbar")
    return out


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=29, body_height=150, cutter=False, removable_holder=True)
    spindle += p.cyl(22, 34, (0, 0, 158), p.ALU_DARK) + p.cyl(6, 14, (0, 0, 182), p.BRASS) + p.cyl(3, 60, (18, 0, 200), p.BLUE)
    frame = m.bed_frame(TABLE_Z, 300, 300, 300, ACCENT)
    frame += m.columns(-80, 380, 62, TABLE_Z - 110, 245) + m.beam(-80, 380, 74, 150)
    frame += m.wall_electronics(560, 780, 380, TABLE_Z - 290, 430.0)
    frame += m.front_panel(TABLE_Z, 300, 300, ["VACUUM", "COOLANT", "LIGHT", "SPINDLE"])
    # Compressor tank on the floor beside the right column (feet bottom at TABLE_Z - 245), on two saddles, piped to the
    # drawbar valve on the column.
    tank_z = TABLE_Z - 245 + 10 + 45
    frame += p.cyl(45, 170, (490, 120, tank_z), p.RED, axis="y") + p.cyl(16, 6, (490, 32, tank_z), p.WHITE, axis="y")
    for y in (60, 180):
        frame += p.box((70, 20, 22), (490, y, TABLE_Z - 234), p.CHARCOAL)
    frame += p.belt([(490, 150, tank_z + 44), (470, 150, TABLE_Z - 140), (420, 150, TABLE_Z - 95)], width=4, thickness=4, color=p.BLACK)
    frame += p.box((40, 26, 34), (400, 150, TABLE_Z - 88), p.ALU, tag=None)
    slots = next(device["slots"] for device in definition["peripherals"] if device["type"] == "tool_changer")
    visuals = {"frame": frame, "y_carriage": m.moving_table(TABLE_Z, 300, 300) + rack(slots), "x_gantry": m.x_carriage(74, 150),
               "z_slide": m.z_slide(spindle, accent=ACCENT)}
    return merge(definition, visuals)
