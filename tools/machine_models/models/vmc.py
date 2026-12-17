"""Parametric vertical machining centre shared by the named mills: a cast base and a column at the back carry the head
(Z); a saddle on the base moves the table in Y and the table slides on the saddle in X, as on a real knee-less mill, so the
tool stays still in X and Y. Joint conventions follow the project's moving-table mills: the saddle moves +Y with the Y axis and
the table moves -X with the X axis, so the tool moves +X and towards the front over the stock, the tool tip is at (0, 0, -40)
with Z at 0 and the work area is part-frame x 0..tx, y -ty..0 with the stock origin on the table top at the part frame origin."""
import math
from dataclasses import dataclass

import parts as p
from models import mill_frame as m
from models.common import merge, prismatic

TIP = m.TIP_Z


@dataclass
class Vmc:
    tx: float
    ty: float
    tz: float
    tw: float  # table length (X)
    td: float  # table depth (Y)
    floor_to_table: float
    spindle_r: float = 60.0
    spindle_h: float = 260.0
    col_half: float = 380.0  # half width of the column
    col_depth: float = 520.0
    body: tuple = (0.80, 0.82, 0.85)
    accent: tuple = (0.75, 0.05, 0.08)
    door: tuple = (0.04, 0.04, 0.05)
    enclosure: bool = True
    slots: int = 0
    slot_radius: float = 300.0
    tslot_pitch: float = 63.5

    @property
    def table_top(self) -> float:
        return TIP - self.tz

    @property
    def floor(self) -> float:
        return self.table_top - self.floor_to_table

    @property
    def y_col(self) -> float:
        return self.ty + 70.0  # front face of the column

    @property
    def y_front(self) -> float:
        return -self.td - 140.0

    @property
    def half_x(self) -> float:
        return (self.tx + self.tw) / 2 + 60.0

    @property
    def head_top(self) -> float:
        return TIP + 68 + self.spindle_h + 330.0

    @property
    def base_top(self) -> float:
        return self.table_top - 150.0


def base_and_column(c: Vmc) -> list:
    tt, fl, bt = c.table_top, c.floor, c.base_top
    cy = (c.y_front + c.y_col + c.col_depth) / 2
    out = p.box((2 * c.half_x - 100, c.y_col + c.col_depth - c.y_front, bt - fl - 120), (0, cy, (bt + fl + 120) / 2), c.body)
    out += p.box((2 * c.half_x - 40, c.y_col - c.y_front + 40, 70), (0, (c.y_front + c.y_col) / 2 - 30, bt - 35 + 0.0), c.body)
    # Y ways on the base, with the Y ball screw and its motor at the back.
    for x in (-c.tw * 0.28, c.tw * 0.28):
        out += p.rail("y", c.y_col - c.y_front - 120, (x, (c.y_front + c.y_col) / 2 - 40, bt + 3), face="z", width=32)
    out += p.lead_screw("y", c.y_col - c.y_front - 160, (0, (c.y_front + c.y_col) / 2 - 40, bt - 6), radius=14, tag="turn:joint_y:48")
    out += p.motor((0, c.y_col - 40, bt - 6), shaft="y", direction=-1, size=86, length=90, pulley=False)
    out += p.switch((c.tw * 0.28 + 40, c.y_col - 70, bt + 8), axis="y")
    # Column: a tall casting behind the head, with Z ways and the Z screw on its front face.
    top = c.head_top
    out += p.box((2 * c.col_half, c.col_depth, top - bt), (0, c.y_col + c.col_depth / 2, (top + bt) / 2), c.body)
    out += p.box((2 * c.col_half + 20, c.col_depth * 0.5, 120), (0, c.y_col + c.col_depth * 0.75, top + 60), c.body)
    out += p.box((2 * c.col_half - 40, 14, 160), (0, c.y_col + 2, bt + 100), c.accent)
    for x in (-c.col_half * 0.55, c.col_half * 0.55):
        out += p.rail("z", top - bt - 120, (x, c.y_col - 5, (top + bt) / 2 + 20), face="y", width=34)
    out += p.lead_screw("z", top - bt - 160, (0, c.y_col - 20, (top + bt) / 2 + 20), radius=14, tag="turn:joint_z:48")
    out += p.box((220, 120, 120), (0, c.y_col + 30, top + 130), p.CHARCOAL) + p.motor((0, c.y_col + 30, top + 190), shaft="z", direction=-1, size=86, length=90, pulley=False)
    out += p.switch((c.col_half * 0.55 + 60, c.y_col - 10, top - 80), axis="x")
    # Feet and floor plate.
    for x in (-c.half_x + 120, c.half_x - 120):
        for y in (c.y_front + 80, c.y_col + c.col_depth - 80):
            out += p.box((140, 140, 120), (x, y, fl + 60), p.CHARCOAL) + p.foot((x, y, fl - 8))
    # Electronics on the wall behind the machine, to its left at eye level (a backer board, not the floor).
    out += m.wall_electronics(-c.half_x - 300, -c.half_x - 560, c.y_col + c.col_depth + 220, fl, 1250.0)
    # Continuous plinth and service panels below the way covers.
    out += p.box((2*c.half_x-220, 100, 120), (0, c.y_front+80, fl+60), p.CHARCOAL)
    for side in (-1, 1):
        cx = side*(c.half_x-60)/2
        out += p.box((c.half_x-85, 16, bt-fl-190), (cx, c.y_front-9, (bt+fl+120)/2), c.body)
        out += p.box((104, 22, 16), (cx, c.y_front-26, bt-100), p.CHARCOAL)
        for i in range(6):
            out += p.box((158, 4, 8), (cx, c.y_front-18, fl+200+i*22), p.ALU_DARK)
    # Pendant: display and keys on an arm at the front right.
    px, py, pz = c.half_x - 140, c.y_front - 120, c.table_top + 260
    out += p.box((70, 70, 20), (px + 140, c.y_front - 40, pz), p.CHARCOAL) + p.box((40, 40, 20), (px + 80, c.y_front - 70, pz), p.CHARCOAL)
    out += p.box((420, 70, 320), (px, py, pz), c.door)
    out += p.display((px, py - 38, pz + 55), size=(340, 8, 170)) + p.box((340, 6, 50), (px, py - 38, pz - 105), p.ALU_DARK)
    for i in range(10):
        out += p.box((24, 4, 18), (px - 150 + i * 33, py - 42, pz - 105), p.STEEL)
    out += p.estop((px + 170, py - 36, pz - 60))
    out += p.box((52, 200, 52), (px, py+116, pz), p.CHARCOAL)
    out += p.box((52, 52, pz-bt), (px, py+190, (pz+bt)/2), p.CHARCOAL)
    if c.enclosure:
        out += guards(c)
    else:
        for x in (-c.half_x+42, c.half_x-42):
            out += p.box((6, c.y_col-c.y_front, 255), (x, (c.y_col+c.y_front)/2, bt+125), c.body)
        out += p.box((2*c.half_x-82, 8, 170), (0, c.y_front, bt+85), c.body)
    if c.slots:
        out += tool_carousel(c)
    return out


def guards(c: Vmc) -> list:
    """Sheet-metal enclosure: translucent side, roof and front door panels in a painted frame."""
    bt, top = c.base_top, c.head_top
    xs, y0, y1 = c.half_x - 60, c.y_front, c.y_col
    h = top - bt - 160
    zc = bt + 80 + h / 2
    glass = (0.35, 0.5, 0.58, 0.14)
    out = []
    out += p.box((2*xs, 54, 112), (0, y0, top-80), c.body)
    out += p.box((2*xs, 16, 25), (0, y0-34, top-115), c.accent)
    out += p.box((2*xs, 28, h*.24), (0, y0, bt+80+h*.12), c.body)
    for side in (-1, 1):
        out += p.box((xs*.26, 40, h), (side*xs*.87, y0, zc), c.body)
        out += p.box((28, 20, h*.74), (side*15, y0-12, bt+80+h*.60), c.door)
        out += p.box((12, y1-y0, h*.26), (side*xs, (y1+y0)/2, bt+80+h*.13), c.body)
    for x in (-xs, xs):
        out += p.panel((6, y1 - y0, h), (x, (y0 + y1) / 2, zc), glass)
        for y in (y0, y1):
            out += p.box((30, 30, h), (x, y, zc), c.body)
        out += p.box((30, y1 - y0, 30), (x, (y0 + y1) / 2, bt + 80 + h), c.body)
    out += p.panel((2 * xs, y1 - y0, 6), (0, (y0 + y1) / 2, bt + 80 + h), (0.35, 0.5, 0.58, 0.1))
    out += p.panel((2 * xs - 60, 6, h * 0.72), (0, y0, bt + 80 + h * 0.6), glass)
    for dx in (-xs * 0.5, xs * 0.5):
        out += p.box((14, 14, h * 0.72 + 40), (dx, y0 - 3, bt + 80 + h * 0.6), c.door)
    out += p.box((2 * xs, 30, 90), (0, y0, bt + 80 + 45), c.body) + p.box((2 * xs, 14, 40), (0, y0 - 8, bt + 80 + 110), c.accent)
    out += p.box((14, 40, 200), (-60, y0 - 20, bt + 80 + h * 0.45), p.STEEL) + p.box((14, 40, 200), (60, y0 - 20, bt + 80 + h * 0.45), p.STEEL)
    return out


def tool_carousel(c: Vmc) -> list:
    """Side-mount tool changer on the right of the column: a disc of tool pockets, each with a holder and its tool."""
    r = c.slot_radius
    xc, yc, zc = c.col_half + r * 0.35 + 80, c.y_col + 140, c.base_top + (c.head_top - c.base_top) * 0.45
    out = p.cyl(r + 40, 36, (xc, yc, zc), p.CHARCOAL, axis="x") + p.cyl(60, 90, (xc + 30, yc, zc), p.ALU_DARK, axis="x")
    out += p.box((40, 120, 200), (xc - 60, yc - 40, zc + r + 50), c.accent)
    for i in range(c.slots):
        a = i / c.slots * math.tau
        y, z = yc + r * math.cos(a), zc + r * math.sin(a)
        out += p.cyl(30, 70, (xc + 52, y, z), p.STEEL, axis="x") + p.cyl(22, 40, (xc + 108, y, z), p.ALU_DARK, axis="x")
        out += p.cyl(4 + (i % 5) * 1.2, 70, (xc + 160, y, z), p.ALU, axis="x")
    return out


def saddle(c: Vmc) -> list:
    """The saddle: a cast block on the Y ways with the X ways on top and the X ball screw and motor."""
    y0 = -c.td / 2 - 30
    out = p.box((c.tw * 0.9, c.td + 60, 90), (0, y0, c.table_top - 60 - 45 - 5), c.body)
    out += p.box((c.tw * 0.9 + 20, c.td + 60, 18), (0, y0, c.table_top - 60 - 100), c.accent)
    for dy in (-c.td * 0.3, c.td * 0.3):
        out += p.rail("x", c.tw * 0.86, (0, y0 + dy, c.table_top - 60 - 2), face="z", width=32)
    out += p.lead_screw("x", c.tw * 0.8, (0, y0, c.table_top - 60 - 30), radius=13, tag="turn:joint_x:48")
    out += p.motor((c.tw * 0.45 + 40, y0, c.table_top - 60 - 30), shaft="x", direction=-1, size=86, length=90, pulley=False)
    out += p.switch((-c.tw * 0.3, y0 - c.td * 0.3, c.table_top - 60 + 6), axis="x")
    return out


def table(c: Vmc) -> list:
    """The T-slot table, centred on x = tx / 2 with its back edge at y = 0 when the saddle is home."""
    cx, cy = c.tx / 2, -c.td / 2
    out = p.t_slot_table((c.tw, c.td, 60), (cx, cy, c.table_top - 30), color=(0.62, 0.64, 0.67), slots_along="x", pitch=c.tslot_pitch)
    for x in (cx - c.tw * 0.36, cx + c.tw * 0.36):
        for y in (cy - c.td * 0.3, cy + c.td * 0.3):
            out += p.rail_carriage("x", (x, y, c.table_top - 66), face="z", width=40, length=110)
    out += p.box((70, c.td + 20, 30), (cx - c.tw / 2 - 40, cy, c.table_top - 40), c.body) + p.box((70, c.td + 20, 30), (cx + c.tw / 2 + 40, cy, c.table_top - 40), c.body)
    out += p.box((c.tw, 14, 36), (cx, cy - c.td / 2 - 8, c.table_top - 22), p.ALU_DARK)
    return out


def head(c: Vmc) -> list:
    """The head: spindle cartridge in a cast headstock on the Z ways, motor and drawbar on top, coolant nozzles at the nose."""
    r, h = c.spindle_r, c.spindle_h
    out = p.spindle((0, 0, TIP), body_radius=r, body_height=h, color=c.body)
    top = TIP + 68 + h
    hw = 2 * r + 160
    y_back = c.y_col - 30
    out += p.box((hw, y_back + r + 30, h + 120), (0, (y_back - r - 30) / 2, TIP + 68 + (h + 120) / 2 - 30), c.body)
    out += p.box((hw + 20, 40, h + 140), (0, y_back - 20, TIP + 68 + (h + 140) / 2 - 40), c.accent)
    for x in (-c.col_half * 0.55, c.col_half * 0.55):
        out += p.rail_carriage("z", (x, c.y_col - 24, TIP + 120), face="y", width=60, length=150) + p.rail_carriage("z", (x, c.y_col - 24, TIP + h), face="y", width=60, length=150)
    out += p.cyl(r * 1.1, 240, (0, 0, top + 120), p.CHARCOAL) + p.fan((r * 1.1 + 12, 0, top + 120), axis="x", size=80, tag="spin:spindle")
    out += p.cyl(30, 90, (0, 0, top + 285), p.ALU_DARK) + p.cyl(14, 60, (0, 0, top + 360), p.BRASS)
    for sx in (-1, 1):
        out += p.cyl(7, 120, (sx * (r + 26), -r - 10, TIP + 130), p.STEEL) + p.cyl(8, 60, (sx * (r + 26) - sx * 12, -r - 40, TIP + 60), p.BLACK, rot=(0, sx * 40, 0))
    out += p.box((120, 20, 70), (0, -r - 14, TIP + 68 + h * 0.8), c.accent)
    return out


def build(definition: dict, c: Vmc) -> dict:
    visuals = {"frame": base_and_column(c), "y_carriage": saddle(c), "x_table": table(c), "z_slide": head(c)}
    joints = [
        prismatic("joint_y", "frame", (0, 1, 0), {"axis": {"axis": "y"}}, (0.0, c.ty)),
        prismatic("joint_x", "y_carriage", (-1, 0, 0), {"axis": {"axis": "x"}}, (0.0, c.tx)),
        prismatic("joint_z", "frame", (0, 0, 1), {"axis": {"axis": "z"}}, (-c.tz, 0.0)),
    ]
    attach = {"y_carriage": [], "x_table": [{"workpiece_mount": {"mount_id": "table_mount", "offset": {"translation": [0.0, 0.0, c.table_top]}}}]}
    return merge(definition, visuals, links=[("x_table", "joint_x")], joints=joints, attach=attach, drop=("x_gantry",))


def spec_edits(c: Vmc, rpm: float, watts: float, camera: tuple) -> list:
    """Edits of the mill base text shared by the VMC specs (axis ranges are set by the spec itself)."""
    return [
        ("rpm_at_full_duty = 24000.0", f"rpm_at_full_duty = {rpm}"),
        ("max_rpm = 24000.0", f"max_rpm = {rpm}"),
        ("min_rpm = 1200.0", "min_rpm = 100.0"),
        ("power_watts = 800.0", f"power_watts = {watts}"),
        ('attached_to = "y_carriage"\nfootprint = { box = { size = [280.0, 280.0, 20.0] } }\nmount_offset = { translation = [0.0, 0.0, -100.0] }',
         f'attached_to = "x_table"\nfootprint = {{ box = {{ size = [{c.tw}, {c.td}, 20.0] }} }}\nmount_offset = {{ translation = [0.0, 0.0, {c.table_top}] }}'),
        ("offset = { translation = [150.0, -480.0, 460.0], rotation_euler_deg = [51.0, 0.0, 0.0] }",
         f"offset = {{ translation = [{camera[0]}, {camera[1]}, {camera[2]}], rotation_euler_deg = [{camera[3]}, 0.0, 0.0] }}"),
    ]


def slot_block(count: int, tx: float, ty: float) -> tuple:
    """The base's six-slot rack text and the text for `count` slots spread over the X travel."""
    old = "slots = [\n" + "".join(f'  {{ slot_id = "t{i + 1}", position_mm = [{40.0 + 44 * i}, 285.0, -12.0] }},\n' for i in range(6)) + "]"
    step = (tx - 40.0) / max(count - 1, 1)
    new = "slots = [\n" + "".join(f'  {{ slot_id = "t{i + 1}", position_mm = [{round(20.0 + step * i, 1)}, {round(ty - 15.0, 1)}, -12.0] }},\n' for i in range(count)) + "]"
    return old, new


def atc_edits(c: Vmc) -> list:
    old, new = slot_block(c.slots, c.tx, c.ty)
    return [(old, new), ('name = "Tool rack"', 'name = "Side-mount tool changer"'), ('kind = "rack_linear"', 'kind = "carousel"')]
