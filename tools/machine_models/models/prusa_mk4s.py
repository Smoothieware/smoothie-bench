"""Original Prusa MK4S (Prusa Research, Czech Republic): bed-slinger i3 with a black steel frame, orange printed parts,
two Z lead screws at the rear uprights, an X beam with the Nextruder direct-drive head, a magnetic heatbed with a
removable PEI spring-steel sheet and a tilted 3.5 inch LCD.

Sources: Prusa's product page (build volume 250 x 210 x 220 mm; outer size 500 x 550 x 400 mm without spool; 7 kg; nozzle up
to 290 C, bed up to 120 C; Trinamic 2130 drivers; 0.9 degree X and Y motors; xBuddy board) and Prusa's public assembly photos.
Joint zero: nozzle at the front-left corner of the plate, bed at the rear, nozzle touching the sheet."""
import parts as p
from derive import Spec
from models.common import merge, prismatic

WIDE, DEEP, HIGH = 250.0, 210.0, 220.0
ORANGE = (0.95, 0.30, 0.02)
FRAME = (0.025, 0.027, 0.032)
SHEET = (0.30, 0.20, 0.03)

SPEC = Spec(
    base="bedslinger_220",
    template_id="prusa_mk4s",
    name="Prusa MK4S",
    description="Original Prusa MK4S: 250 x 210 x 220 mm bed-slinger with a Nextruder direct-drive head, 290 C hot end and 120 C bed.",
    comment="Original Prusa MK4S (Prusa Research), 250 x 210 x 220 mm FDM printer, moving bed. One board.",
    axes={
        "x": {"max": "250.0", "max_speed": "200.0", "max_acceleration": "4000.0"},
        "y": {"max": "210.0", "max_speed": "200.0", "max_acceleration": "4000.0"},
        "z": {"max": "220.0", "max_speed": "12.0", "max_acceleration": "200.0"},
    },
    actuators={0: {"steps_per_unit": "100.0"}, 1: {"steps_per_unit": "100.0"}, 3: {"steps_per_unit": "830.0"}},
    power_on_positions="[[0, 125.0], [1, 105.0], [2, 20.0], [3, 0.0]]",
    replace=[
        ("max_temp_c = 280.0", "max_temp_c = 290.0"),
        ("footprint = { box = { size = [220.0, 220.0, 6.0] } }", "footprint = { box = { size = [250.0, 210.0, 2.0] } }"),
        ("offset = { translation = [125.0, -350.0, 250.0], rotation_euler_deg = [60.0, 0.0, 0.0] }", "offset = { translation = [125.0, -420.0, 260.0], rotation_euler_deg = [60.0, 0.0, 0.0] }"),
    ],
)


def bed() -> list:
    """Y carriage: spring-steel sheet on the magnetic heatbed, aluminium plate, four linear bearings and the belt clamp."""
    out = p.box((WIDE, DEEP, 1.0), (WIDE / 2, DEEP / 2, -0.5), SHEET)
    out += p.box((WIDE + 6, DEEP + 18, 3), (WIDE / 2, DEEP / 2, -2.5), p.CHARCOAL)
    out += p.box((WIDE + 4, DEEP + 14, 1.5), (WIDE / 2, DEEP / 2, -4.2), (0.8, 0.12, 0.01), tag="glow:bed_heater")
    out += p.box((WIDE + 10, DEEP + 22, 5), (WIDE / 2, DEEP / 2, -7.5), p.ALU)
    for x in (-3, WIDE + 3):
        out += p.box((6, DEEP + 12, 14), (x, DEEP / 2, -3), p.CHARCOAL)  # sheet retaining edges
    out += p.box((70, 6, 3), (WIDE / 2, -5, -1.5), ORANGE)  # sheet front tab
    out += p.screws([(x, y, -10.4) for x in (8, WIDE - 8) for y in (6, DEEP - 6)])
    for x in (WIDE / 2 - 95, WIDE / 2 + 95):
        for y in (14, DEEP - 14):
            out += p.cyl(8, 24, (x, y, -22), p.ALU_DARK, axis="y") + p.cyl(6.2, 24.4, (x, y, -22), p.STEEL, axis="y")
    out += p.box((WIDE - 40, DEEP - 40, 4), (WIDE / 2, DEEP / 2, -14), ORANGE)  # printed carriage
    out += p.box((22, 30, 8), (WIDE / 2, DEEP / 2, -22), ORANGE) + p.box((6, 28, 3), (WIDE / 2, DEEP / 2, -27), p.BLACK)  # belt clamp
    out += p.box((14, 3, 40), (WIDE / 2 + 30, DEEP + 12, -22), p.WHITE, rot=(20, 0, 0))  # ribbon cable
    return out


def frame() -> list:
    """Base plate, two Y rods, the rear uprights with their Z screws and motors, Y motor and belt, electronics, LCD."""
    out = []
    base_y0, base_y1 = -DEEP - 50, DEEP + 50
    for x in (0.28 * WIDE, 0.72 * WIDE):
        out += p.cyl(4, base_y1 - base_y0 - 30, (x, (base_y0 + base_y1) / 2, -34), p.STEEL, axis="y")
    for y in (base_y0 + 15, base_y1 - 15):
        out += p.box((WIDE + 150, 8, 26), (WIDE / 2, y, -45), FRAME) + p.box((WIDE + 150, 38, 4), (WIDE / 2, y - 6 * (1 if y < 0 else -1), -56), FRAME)
        for x in (-70, WIDE + 70):
            out += p.foot((x, y, -62))
    out += p.box((WIDE + 150, base_y1 - base_y0 - 30, 4), (WIDE / 2, (base_y0 + base_y1) / 2, -59), FRAME)  # base plate
    out += p.motor((WIDE / 2, base_y1 - 30, -38), shaft="y", direction=-1, size=42, length=34)
    out += p.belt([(WIDE / 2, base_y0 + 40, -30), (WIDE / 2, base_y1 - 40, -30)], plane="y")
    out += p.idler((WIDE / 2, base_y0 + 40, -30), axis="x", radius=8, width=8)
    y_back = 60.0
    for x in (-52, WIDE + 52):  # rear uprights: steel sheet, Z screw, Z motor, smooth rod
        out += p.box((8, 70, 400), (x - 24 * (1 if x < 0 else -1), y_back, 130), FRAME)
        out += p.lead_screw("z", 380, (x, y_back - 26, 120), radius=4, tag="turn:joint_z:45")
        out += p.cyl(4, 380, (x, y_back - 8, 120), p.STEEL)
        out += p.motor((x, y_back - 26, -62), shaft="z", direction=1, size=42, length=34, pulley=False) + p.coupler("z", (x, y_back - 26, -44))
    out += p.box((WIDE + 150, 8, 92), (WIDE / 2, y_back + 42, -10), FRAME)  # rear panel behind the bed
    out += p.psu((WIDE / 2 - 20, y_back + 80, -20), size=(120, 40, 78))
    out += p.box((90, 8, 70), (WIDE / 2 + 80, y_back + 49, 25), p.GREEN_PCB) + p.screws([(WIDE / 2 + 80 + dx, y_back + 44, 25 + dz) for dx in (-38, 38) for dz in (-28, 28)], axis="y")  # xBuddy
    out += p.box((24, 60, 20), (WIDE / 2 + 152, y_back + 20, -25), p.BLACK)  # power switch and inlet
    out += p.box((80, 14, 54), (WIDE + 88, -92, -28), FRAME, rot=(-18, 0, 0))  # LCD housing, front right
    out += p.box((70, 2, 42), (WIDE + 88, -99, -23), (0.01, 0.09, 0.16), rot=(-18, 0, 0), tag="glow:power")
    out += p.box((26, 10, 10), (WIDE + 88, -82, -48), ORANGE) + p.cyl(7, 10, (WIDE + 108, -92, -40), ORANGE, axis="y")  # knob
    out += p.box((WIDE + 120, 12, 26), (WIDE / 2, y_back + 58, 322), p.CHARCOAL)  # top brace
    out += p.box((6, 70, 6), (-5, y_back + 105, 250), FRAME) + p.box((6, 70, 6), (WIDE + 5, y_back + 105, 250), FRAME)
    out += p.spool((WIDE / 2, y_back + 120, 250), axis="x", radius=100, width=62, color=ORANGE, tag="spin:extruder")
    out += p.cyl(6, 120, (WIDE / 2, y_back + 120, 250), p.CHARCOAL, axis="x")
    return out


def gantry() -> list:
    """X beam (two rods in a printed housing) on the Z screws, with the X motor and belt."""
    out = p.cyl(4, WIDE + 116, (WIDE / 2, 34, 56), p.STEEL, axis="x") + p.cyl(4, WIDE + 116, (WIDE / 2, 34, 78), p.STEEL, axis="x")
    out += p.box((WIDE + 40, 12, 18), (WIDE / 2, 44, 67), FRAME)
    for x in (-52, WIDE + 52):
        out += p.box((46, 40, 40), (x, 34, 67), ORANGE) + p.cyl(9, 30, (x, 34 - 26 + 26, 67), p.ALU_DARK, axis="y")
        out += p.screws([(x + dx, 13, 67 + dz) for dx in (-14, 14) for dz in (-10, 10)], axis="y")
    out += p.motor((-74, 44, 67), shaft="x", direction=-1, size=42, length=34, pulley=True)
    out += p.belt([(-60, 28, 60), (WIDE + 56, 28, 60)], plane="z")
    out += p.cable_chain([(WIDE + 60, 50, 74), (WIDE + 60, 64, 120)])
    return out


def head() -> list:
    """Nextruder: orange body with the filament gears, a pancake motor behind, hot end, fan shroud and the load-cell tip."""
    out = p.hotend((0, 0, 0))
    out += p.box((52, 26, 74), (0, 14, 70), ORANGE) + p.box((40, 6, 52), (0, 2, 72), p.CHARCOAL)  # carriage and extruder gearbox
    out += p.motor((0, 28, 78), shaft="y", direction=1, size=36, length=20, pulley=False)  # Nextruder motor behind
    out += p.cyl(4, 18, (0, -2, 118), p.STEEL, axis="y") + p.cyl(2, 70, (0, -2, 154), p.WHITE)  # filament entry, PTFE
    out += p.box((30, 22, 22), (-30, 6, 24), p.CHARCOAL) + p.cyl(7, 6, (-32, 6, 24), p.ALU, axis="x")  # heatbreak fan on the left
    out += p.box((14, 40, 22), (28, -8, 22), ORANGE, rot=(0, 0, 12), tag="spin:part_fan")  # part fan shroud
    out += p.box((20, 8, 6), (0, -12, 56), p.GREEN_PCB)  # input shaper/loadcell board
    return out


def build(definition: dict) -> dict:
    joints = [
        prismatic("joint_y", "frame", (0, -1, 0), {"solver_output": {"joint": "y"}}, (0.0, DEEP)),
        prismatic("joint_z", "frame", (0, 0, 1), {"solver_output": {"joint": "z"}}, (0.0, HIGH)),
        prismatic("joint_x", "y_carriage", (1, 0, 0), {"solver_output": {"joint": "x"}}, (0.0, WIDE)),
    ]
    links = [("bed", "joint_y"), ("y_carriage", "joint_z")]
    return merge(definition, {"frame": frame(), "bed": bed(), "y_carriage": gantry(), "printhead": head()}, links=links, joints=joints)


CATALOGUE = {
    "name": "Prusa MK4S", "subcategory": "printers",
    "blurb": "The Original Prusa MK4S: a 250 x 210 x 220 mm bed-slinger with a direct-drive Nextruder, 290 C nozzle and 120 C bed.",
    "tags": ["printer", "3d print", "fdm", "prusa", "bed slinger", "mk4s"], "compat": ["spool:1.75"], "mass_g": 7000, "places": "s",
    "extruder": True, "class": "desktop", "color": "#f26b1d", "accent": "#26282c", "heated": True,
}
