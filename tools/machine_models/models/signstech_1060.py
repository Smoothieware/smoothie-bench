"""Signstech 1060SP (Signstech International, China; also sold as 1060 CO2 laser; the Robotseed RS-1060L is the same class): a
floor-standing 90 to 100 W CO2 laser with a 1000 x 600 mm work area, a detachable aluminium bed on a motorised table, a black
cabinet on casters with a cream upper body, an open-front work chamber and a rear-hinged lid with an orange window.

Sources: Signstech's Made-in-China listing for the 1060SP (work area 1000 x 600 mm; Reci S2 tube rated 90 W, max 100 W; speed 0 to
1000 mm/s; resolution 0.025 mm; machine 1550 x 1100 x 1100 mm; net weight 200 kg; CW-3000 chiller; USB) and the Robotseed laser
manuals (lens 2 in default, optional 4 in; three-mirror flying optics, red-dot pointer, air assist, exhaust). The Z travel (200 mm),
the proportions and colours are measured from the one product photo of the Signstech listing (front view, lid open), and the depth and Z travel are estimates, not confirmed; signstech.com's own product page returned 404 when fetched."""
import math

import parts as p
from derive import Spec
from models import laser_cabinet as L
from models.common import merge

C = L.Laser(wide=1000.0, deep=600.0, z_max=200.0, accent=(0.1, 0.25, 0.6))

CREAM, SHELL = (0.86, 0.84, 0.76), (0.025, 0.025, 0.03)
X0, X1, Y0, Y1 = -275.0, 1275.0, -120.0, 980.0  # 1550 mm wide, 1100 mm deep
FLOOR, DECK, TOP, HOUSE_BACK = -600.0, -10.0, 335.0, 650.0
IN0, IN1 = -25.0, 1025.0  # the work chamber between the two cream housings
LID_ANGLE = 100.0  # as in the photo, leaning a little past vertical
SPEC = Spec(
    base="laser_co2_600",
    template_id="signstech_1060",
    name="Signstech 1060",
    description="Signstech 1060SP: floor-standing 100 W CO2 laser with a 1000 x 600 mm work area and a motorised table.",
    comment="Signstech 1060SP, floor-standing CO2 laser, 1000 x 600 mm work area, 100 W. One board.",
    axes={
        "x": {"max": "1000.0", "max_speed": "1000.0", "max_acceleration": "6000.0"},
        "y": {"max": "600.0", "max_speed": "1000.0", "max_acceleration": "6000.0"},
        "z": {"max": "200.0"},
    },
    power_on_positions="[[0, 800.0], [1, 200.0], [2, 20.0]]",
    replace=L.laser_replacements(C, 100.0),
)


def lid_point(x: float, s: float, t: float = 0.0) -> tuple:
    """World point at `x`, `s` mm up the open lid from its rear hinge and `t` mm out of its face."""
    a = math.radians(LID_ANGLE - 20.0)
    return (x, HOUSE_BACK + s * math.cos(a) - t * math.sin(a), TOP + s * math.sin(a) + t * math.cos(a))


def lid_box(size_x: float, size_s: float, size_t: float, x: float, s: float, t: float, color) -> list:
    return p.box((size_x, size_s, size_t), lid_point(x, s, t), color, rot=(80.0, 0.0, 0.0))


def lid() -> list:
    cx, w, length = (IN0 + IN1) / 2, IN1 - IN0 + 50.0, 520.0
    out = lid_box(w, 40.0, 14.0, cx, 20.0, 0.0, SHELL)  # hinge bar
    out += lid_box(w, 70.0, 16.0, cx, length - 35.0, 0.0, SHELL)  # top rail
    for side in (-1, 1):
        out += lid_box(40.0, length, 16.0, cx + side * (w / 2 - 20.0), length / 2, 0.0, SHELL)
    out += lid_box(w + 80.0, 40.0, 50.0, cx, length + 15.0, 14.0, SHELL)  # overhanging black cap
    out += lid_box(w - 80.0, length - 150.0, 4.0, cx, length / 2 - 5.0, 2.0, (0.92, 0.62, 0.12, 0.55))  # orange laser-safe window
    for side in (-1, 1):  # gas struts from the housings to the lid
        a = lid_point(cx + side * (w / 2 - 10.0), 300.0, 20.0)
        out += p.cyl(7, 250.0, (a[0], a[1] - 20.0, a[2] - 110.0), p.STEEL, axis="z") + p.cyl(4.5, 250.0, (a[0], a[1] - 5.0, a[2] - 70.0), p.ALU)
    return out


def caster(x: float, y: float) -> list:
    z = FLOOR - 40.0
    return p.box((50, 50, 8), (x, y, FLOOR - 4.0), p.CHARCOAL) + p.box((8, 40, 55), (x, y, z + 15.0), p.CHARCOAL) + p.cyl(30, 22, (x, y, z), p.BLACK, axis="x")


def cabinet() -> list:
    cx, cy = (X0 + X1) / 2, (Y0 + Y1) / 2
    w, d = X1 - X0, Y1 - Y0
    wall_h = DECK - FLOOR
    out = p.box((w, d, 8), (cx, cy, FLOOR), p.CHARCOAL)
    for x in (X0, X1):
        out += p.box((8, d, wall_h), (x, cy, FLOOR + wall_h / 2), SHELL)
    out += p.box((w, 8, wall_h), (cx, Y0, FLOOR + wall_h / 2), SHELL) + p.box((w, 8, wall_h), (cx, Y1, FLOOR + wall_h / 2), SHELL)
    out += p.box((w, 8, 6), (cx, Y0 + 40.0, DECK - 3.0), SHELL)  # the front lip of the deck
    out += p.box((w, Y0 + 60.0 - Y0, 6), (cx, Y0 + 30.0, DECK), SHELL)
    # Cream upper housings: the control panel on the left, the yellow plate on the right. Their inner faces stay open so the
    # rails and belts inside are visible.
    hh = TOP - DECK
    for x0, x1 in ((X0, IN0), (IN1, X1)):
        hx, hw = (x0 + x1) / 2, x1 - x0
        out += p.box((hw, 8, hh), (hx, Y0, DECK + hh / 2), CREAM) + p.box((hw, HOUSE_BACK - Y0, 8), (hx, (Y0 + HOUSE_BACK) / 2, TOP), CREAM)
        out += p.box((8, HOUSE_BACK - Y0, hh), (X0 if x0 == X0 else X1, (Y0 + HOUSE_BACK) / 2, DECK + hh / 2), CREAM)
    out += p.box((190, 2, 175), (1150.0, Y0 - 5.0, 120.0), (0.9, 0.75, 0.05))  # the yellow plate
    out += p.display((-150.0, Y0 - 8.0, 280.0), size=(95, 8, 44))
    for i in range(3):
        for j in range(2):
            out += p.box((14, 4, 10), (-215.0 + i * 24.0, Y0 - 6.0, 235.0 - j * 20.0), (0.75, 0.78, 0.8))
    out += p.box((14, 4, 10), (-215.0 + 3 * 24.0, Y0 - 6.0, 235.0), (0.85, 0.85, 0.1))
    # Rear tube compartment under a glass roof, and the rear chamber wall.
    out += p.box((IN1 - IN0, 20, TOP - DECK), (cx, HOUSE_BACK - 10.0, DECK + hh / 2), SHELL)
    out += p.panel((w, Y1 - HOUSE_BACK, 3), (cx, (Y1 + HOUSE_BACK) / 2, TOP), (0.3, 0.35, 0.38, 0.22))
    for x in (X0, X1):
        out += p.box((8, Y1 - HOUSE_BACK, hh), (x, (Y1 + HOUSE_BACK) / 2, DECK + hh / 2), SHELL)
    out += p.box((w, 8, hh), (cx, Y1, DECK + hh / 2), SHELL)
    # Front of the black body: cream drawer panel with two handles, e-stop panel, power switch and socket.
    out += p.box((850, 4, 175), (500.0, Y0 - 5.0, -340.0), (0.84, 0.84, 0.80))
    for x in (330.0, 670.0):
        out += p.box((60, 8, 10), (x, Y0 - 11.0, -340.0), p.ALU)
    out += p.box((80, 4, 34), (-110.0, Y0 - 5.0, -140.0), (0.1, 0.1, 0.1)) + p.estop((-95.0, Y0 - 12.0, -140.0))
    out += p.box((30, 5, 28), (1040.0, Y0 - 5.0, -140.0), (0.75, 0.05, 0.05)) + p.box((40, 6, 36), (1090.0, Y0 - 5.0, -140.0), (0.9, 0.9, 0.9))
    # Tube, hoses and the three-mirror beam path; exhaust fan at the back.
    ty, tz, tx = 800.0, 56.0, 585.0
    out += p.cyl(28, 1250.0, (tx, ty, tz), (0.55, 0.75, 0.85, 0.35), axis="x")
    out += p.cyl(9, 1220.0, (tx, ty, tz), (0.75, 0.35, 0.9), axis="x", tag="glow:laser")
    for x in (tx - 635.0, tx + 635.0):
        out += p.box((18, 70, 70), (x, ty, tz), p.ALU_DARK) + p.cyl(4, 90, (x, ty + 30.0, tz - 40.0), (0.1, 0.35, 0.8))
    out += p.box((30, 30, 44), (-40.0, ty, tz), p.BRASS) + p.cyl(11, 3, (-40.0, ty, tz + 5.0), p.STEEL, axis="y")
    for x in (-40.0, C.wide + 40.0):
        out += p.rail("y", C.deep + 60.0, (x, C.deep / 2, 14.0), width=15) + p.box((30, C.deep + 80.0, 20), (x, C.deep / 2, 0.0), p.ALU)
    out += p.cyl(55, 90, (cx, Y1 + 45.0, FLOOR + 150.0), p.ALU_DARK, axis="y") + p.fan((cx, Y1 + 92.0, FLOOR + 150.0), axis="y", size=90, tag="spin:laser")
    # Motorised table: two lead screws under the bed.
    for x in (C.wide * 0.05, C.wide * 0.95):
        length = -36.0 - (FLOOR + 4.0)
        out += p.lead_screw("z", length, (x, C.deep / 2, FLOOR + 4.0 + length / 2), radius=6, tag="turn:joint_z:45")
        out += p.motor((x, C.deep / 2, FLOOR + 34.0), shaft="z", direction=1, size=42, length=30, pulley=False)
    out += p.smoothieboard((850.0, 300.0, FLOOR + 18.0)) + p.psu((150.0, 330.0, FLOOR + 40.0), size=(150, 100, 55))
    out += p.box((300, 160, 220), (600.0, 400.0, FLOOR + 114.0), (0.7, 0.72, 0.75))  # the laser power supply
    for x in (X0 + 70.0, X1 - 70.0):
        for y in (Y0 + 70.0, Y1 - 70.0):
            out += caster(x, y)
    return out + lid()


def bed() -> list:
    out = p.box((C.wide + 30, C.deep + 30, 4), (C.wide / 2, C.deep / 2, -40.0), p.ALU_DARK)
    for i in range(int(C.wide // 25) + 1):  # steel blades running front to back, as in the photo
        out += p.box((3, C.deep + 10, 28), (i * 25.0, C.deep / 2, -24.0), p.STEEL)
    for y in (40.0, C.deep / 2, C.deep - 40.0):
        out += p.box((C.wide + 10, 12, 8), (C.wide / 2, y, -36.0), p.ALU)
    for x in (C.wide * 0.05, C.wide * 0.95):
        out += p.cyl(13, 16, (x, C.deep / 2, -48.0), p.BRASS) + p.box((40, 40, 6), (x, C.deep / 2, -42.0), p.ALU_DARK)
    return out


def build(definition: dict) -> dict:
    return merge(definition, {"frame": cabinet(), "bed": bed(), "y_carriage": L.gantry(C), "printhead": L.head(C)})


CATALOGUE = {
    "name": "Signstech 1060", "subcategory": "lasers",
    "blurb": "The Signstech 1060SP: a floor-standing 100 W CO2 laser with a 1000 x 600 mm work area, motorised table and water chiller.",
    "tags": ["laser", "co2", "cutter", "engraver", "signstech", "1060", "robotseed"], "mass_g": 200000, "places": "f", "class": "standalone",
    "color": "#1a1a1c", "accent": "#dbd6c2",
}
