"""Gantry pick and place: a beam travelling in X over a board holder, vacuum head on a Z quill, tape feeders along the
front and back, up-looking camera, nozzle rack and pump."""
import parts as p
import panel
from models.common import merge

ACCENT = (0.03, 0.30, 0.45)
TABLE = -50.0
Y0, Y1 = -130.0, 430.0


def frame() -> list:
    base = TABLE - 24
    out = p.box((560, Y1 - Y0 + 40, 14), (200, 150, base), p.ALU)
    for x in (-60, 460):
        for y in (Y0, Y1):
            out += p.foot((x, y, base - 14)) + p.extrusion("z", 220, (x, y, base + 117), section=(40, 40))
    for y in (Y0, Y1):
        out += p.extrusion("x", 560, (200, y, 160), section=(40, 40), color=p.ALU) + p.rail("x", 540, (200, y, 184), width=15)
    out += p.lead_screw("x", 500, (200, Y1 + 28, 160), radius=6, tag="turn:joint_x:72")
    out += p.motor((470, Y1 + 28, 160), shaft="x", direction=-1, size=42, length=40, pulley=False)
    for y in (96, 204):
        out += p.box((220, 10, 12), (200, y, TABLE + 2), p.ALU_DARK)
    out += p.box((190, 100, 1.6), (200, 150, TABLE + 0.8), p.GREEN_PCB) + p.box((20, 20, 2), (200, 150, TABLE + 2.6), p.BLACK)
    for i in range(11):
        for j in range(5):
            out += p.box((4, 2.4, 0.3), (122 + i * 15.5, 118 + j * 16, TABLE + 1.8), p.BRASS)
    for i in range(14):
        x = 30 + i * 26
        for y, side in ((-45, -1), (345, 1)):
            out += p.box((20, 95, 26), (x, y, TABLE - 2), p.ALU_DARK) + p.box((12, 70, 1), (x, y - side * 12, TABLE + 11.5), p.WHITE)
            for k in range(5):
                out += p.box((1.6, 3.2, 1), (x, y - side * (40 - k * 12), TABLE + 12.4), p.BLACK)
            out += p.cyl(28, 9, (x, y + side * 55, TABLE + 14), (0.05, 0.05, 0.06, 0.8), axis="x") + p.cyl(7, 10, (x, y + side * 55, TABLE + 14), p.WHITE, axis="x", tag="spin:tray")
    out += p.box((36, 36, 20), (-25, 150, TABLE - 2), p.BLACK) + p.cyl(11, 10, (-25, 150, TABLE + 12), p.CHARCOAL) + p.cyl(7, 1, (-25, 150, TABLE + 17.5), (0.05, 0.1, 0.35))
    for i in range(4):
        out += p.cyl(4, 14, (-25, 210 + i * 24, TABLE + 2), p.BRASS) + p.cyl(1 + i * 0.6, 8, (-25, 210 + i * 24, TABLE + 13), p.STEEL)
    out += p.cyl(24, 70, (430, 40, TABLE + 10), p.CHARCOAL, axis="y") + p.box((30, 40, 30), (430, 100, TABLE - 2), p.BLUE)
    out += p.smoothieboard((428, 250, TABLE - 8), rot_z=0) + p.estop((460, Y0 - 24, base + 30))
    # Control panel standing on the front edge of the base plate, in front of the two front legs, left of the stop button.
    out += panel.control_panel((180, Y0 - 20 - 6, base - 7 + 55), 440, 110, ["VACUUM", "FEEDERS", "LIGHT", "CAMERA"])
    return out


def beam() -> list:
    length, mid = Y1 - Y0 + 20, (Y0 + Y1) / 2
    out = p.extrusion("y", length, (-34, mid, 215), section=(30, 60), color=ACCENT)
    for y in (Y0, Y1):
        out += p.box((70, 50, 20), (-34, y, 195), p.ALU)
    out += p.rail("y", length - 40, (-18, mid, 228), face="x", width=12) + p.lead_screw("y", length - 60, (-16, mid, 205), radius=5, tag="turn:joint_y:72")
    out += p.motor((-16, Y1 + 6, 205), shaft="y", direction=-1, size=42, length=34, pulley=False)
    out += p.cable_chain([(-60, Y0 + 60, 252), (-60, Y1 - 40, 252)])
    return out


def carriage() -> list:
    return p.box((14, 70, 90), (-8, 0, 205), p.ALU_DARK) + p.motor((10, 28, 240), shaft="y", direction=-1, size=28, length=28)


def head() -> list:
    out = p.cyl(0.9, 4, (0, 0, 2), p.BLACK) + p.cyl(2.2, 10, (0, 0, 9), p.STEEL) + p.cyl(5, 8, (0, 0, 18), p.BRASS)
    out += p.cyl(7, 200, (0, 0, 122), p.STEEL) + p.cyl(13, 14, (0, 0, 34), p.BLACK, tag="spin:nozzle")
    out += p.cyl(12, 8, (0, 0, 224), p.ALU_DARK, tag="spin:nozzle") + p.cyl(2.5, 40, (10, 0, 232), p.WHITE)
    out += p.box((10, 26, 60), (-6, 0, 190), p.ALU) + p.box((22, 22, 26), (6, -26, 100), p.BLACK) + p.cyl(7, 8, (6, -26, 83), (0.05, 0.1, 0.35))
    out += p.ball(2, (0, -14, 38), (0.9, 0.9, 0.9), tag="glow:nozzle")
    return out


def build(definition: dict) -> dict:
    return merge(definition, {"frame": frame(), "x_motion": beam(), "y_motion": carriage(), "head": head()})
