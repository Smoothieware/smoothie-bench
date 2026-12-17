"""1300 x 900 CNC router: welded table with spoilboard, moving gantry on twin ball screws, 2.2 kW spindle with dust shoe."""
import parts as p
import panel
from models import mill_frame as m
from models.common import merge, prismatic

ACCENT = p.BLUE
WIDE, DEEP, TABLE_Z = 1300.0, 900.0, -120.0


def table() -> list:
    out = p.box((WIDE + 40, DEEP + 40, 22), (WIDE / 2, -DEEP / 2, TABLE_Z - 11), p.MDF)
    for i in range(12):
        for j in range(8):
            out += p.cyl(4, 0.4, (60 + i * 107.3, -DEEP + 65 + j * 110, TABLE_Z + 0.2), p.BLACK)
    for i in range(14):
        out += p.extrusion("y", DEEP + 40, (i * 100, -DEEP / 2, TABLE_Z - 40), section=(80, 36), color=p.ALU)
    return out


def base() -> list:
    out = []
    y0, y1 = -DEEP - 130, 130.0
    floor = TABLE_Z - 330
    for x in (-95, WIDE + 95):
        out += p.box((60, y1 - y0, 90), (x, (y0 + y1) / 2, TABLE_Z - 75), p.CHARCOAL)
        out += p.rail("y", y1 - y0 - 40, (x, (y0 + y1) / 2, TABLE_Z - 24), face="z", width=25)
        out += p.lead_screw("y", y1 - y0 - 80, (x + (-45 if x < 0 else 45), (y0 + y1) / 2, TABLE_Z - 70), radius=10, tag="turn:joint_y:36")
        out += p.motor((x + (-45 if x < 0 else 45), y1 + 4, TABLE_Z - 70), shaft="y", direction=-1, size=56, length=80, pulley=False)
        for y in (y0 + 40, (y0 + y1) / 2, y1 - 40):
            out += p.box((70, 70, TABLE_Z - 120 - floor), (x, y, (TABLE_Z - 120 + floor) / 2), p.CHARCOAL)
            out += p.foot((x, y, floor - 8))
        out += p.switch((x, y1 - 30, TABLE_Z - 8), axis="y")
    for y in (y0 + 40, (y0 + y1) / 2, y1 - 40):
        out += p.box((WIDE + 190, 50, 60), (WIDE / 2, y, TABLE_Z - 90), p.CHARCOAL)
    out += p.box((WIDE + 190, 400, 20), (WIDE / 2, -DEEP / 2, floor + 60), p.MDF)
    # Control panel hung on the front cross beam, flush with its top, centred between the front legs.
    out += panel.control_panel((WIDE / 2, y0 + 40 - 25 - 6, TABLE_Z - 186 - 55), 560, 110, [])
    # Electronics on the wall behind the machine, to its right, instead of on the floor shelf.
    out += m.wall_electronics(WIDE + 340, WIDE + 600, y1 + 220, floor, TABLE_Z - floor + 250)
    return out


def gantry() -> list:
    out = m.columns(-95, WIDE + 95, 62, TABLE_Z - 24, 250, color=ACCENT)
    out += m.beam(-95, WIDE + 95, 74, 150, height=130)
    for x in (-95, WIDE + 95):
        out += p.rail_carriage("y", (x, 40, TABLE_Z - 12), width=48, length=70) + p.rail_carriage("y", (x, 140, TABLE_Z - 12), width=48, length=70)
        out += p.box((50, 60, 60), (x + (-45 if x < 0 else 45), 90, TABLE_Z - 62), p.ALU)
    out += p.box((WIDE + 150, 20, 80), (WIDE / 2, 128, 150), ACCENT)
    return out


def build(definition: dict) -> dict:
    spindle = p.spindle((0, 0, m.TIP_Z), body_radius=40, body_height=170) + p.dust_shoe((0, 0, m.TIP_Z + 4), radius=62)
    spindle += p.cyl(5, 90, (-26, 0, 250), p.BLUE) + p.cyl(7, 20, (-26, 0, 208), p.BRASS)
    visuals = {"frame": base(), "y_carriage": table(), "y_gantry": gantry(), "x_gantry": m.x_carriage(74, 150),
               "z_slide": m.z_slide(spindle, width=120, accent=ACCENT)}
    joints = [
        {"joint_id": "joint_table", "parent_link": "frame", "kind": "fixed", "axis_in_parent": [0.0, 0.0, 1.0]},
        prismatic("joint_y", "frame", (0, -1, 0), {"axis": {"axis": "y"}}, (0.0, DEEP)),
        prismatic("joint_x", "y_gantry", (1, 0, 0), {"axis": {"axis": "x"}}, (0.0, WIDE)),
    ]
    links = [("y_carriage", "joint_table"), ("y_gantry", "joint_y")]
    return merge(definition, visuals, links=links, joints=joints)
