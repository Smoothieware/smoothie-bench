"""SCARA pick and place: a two-link arm over a PCB holder, vacuum nozzle on a Z quill, tape feeders, up-looking camera,
nozzle rack and vacuum pump. The arm links themselves are drawn from the effector position, like delta rods."""
import parts as p
import panel
from models.common import merge

ACCENT = (0.03, 0.30, 0.45)
SHOULDER = (100.0, -60.0)
TABLE = -50.0


def head() -> list:
    out = p.cyl(0.9, 4, (0, 0, 2), p.BLACK) + p.cyl(2.2, 10, (0, 0, 9), p.STEEL) + p.cyl(5, 8, (0, 0, 18), p.BRASS)
    out += p.cyl(7, 190, (0, 0, 117), p.STEEL) + p.cyl(11, 8, (0, 0, 214), p.ALU_DARK, tag="spin:nozzle")
    out += p.cyl(14, 14, (0, 0, 34), p.BLACK, tag="spin:nozzle") + p.cyl(2.5, 30, (11, 0, 36), p.WHITE) + p.ball(2, (0, -14, 36), (0.9, 0.9, 0.9), tag="glow:nozzle")
    return out


def frame() -> list:
    x0, x1, y0, y1 = -110.0, 300.0, -150.0, 230.0
    base = TABLE - 22
    out = p.box((x1 - x0, y1 - y0, 14), ((x0 + x1) / 2, (y0 + y1) / 2, base), p.ALU)
    out += p.screws([(x, y, base + 8) for x in (x0 + 12, x1 - 12) for y in (y0 + 12, y1 - 12)], radius=5)
    for x in (x0 + 25, x1 - 25):
        for y in (y0 + 25, y1 - 25):
            out += p.foot((x, y, base - 14))
    # PCB holder: two grooved rails and a bare green board with pads.
    for y in (-4, 104):
        out += p.box((170, 9, 12), (60, y, TABLE + 2), p.ALU_DARK) + p.screws([(-18, y, TABLE + 9), (138, y, TABLE + 9)])
    out += p.box((140, 102, 1.6), (60, 50, TABLE + 0.8), p.GREEN_PCB)
    for i in range(8):
        for j in range(5):
            out += p.box((4, 2.4, 0.3), (5 + i * 15.5, 18 + j * 16, TABLE + 1.8), p.BRASS)
    out += p.box((14, 14, 2), (60, 50, TABLE + 2.6), p.BLACK)
    # Shoulder column with its two motors stacked under the arm joint.
    sx, sy = SHOULDER
    out += p.cyl(38, 110, (sx, sy, base + 62), p.CHARCOAL) + p.cyl(44, 10, (sx, sy, base + 12), ACCENT) + p.cyl(30, 22, (sx, sy, 62), p.ALU)
    out += p.motor((sx, sy - 55, base + 52), shaft="z", direction=1, length=45) + p.motor((sx + 58, sy - 10, base + 52), shaft="z", direction=1, length=45)
    out += p.belt([(sx, sy - 55, base + 68), (sx, sy, base + 68), (sx + 58, sy - 10, base + 68)])
    out += p.cyl(9, 24, (sx, sy, 92), p.STEEL)
    # Eight tape feeders along the right side.
    for i in range(8):
        y = -80 + i * 26
        out += p.box((95, 20, 26), (245, y, TABLE - 2), p.ALU_DARK) + p.box((70, 12, 1), (232, y, TABLE + 11.5), p.WHITE)
        for k in range(6):
            out += p.box((3.2, 1.6, 1), (208 + k * 10, y, TABLE + 12.4), p.BLACK)
        out += p.cyl(34, 9, (306, y, TABLE + 14), (0.05, 0.05, 0.06, 0.75), axis="y") + p.cyl(9, 10, (306, y, TABLE + 14), p.WHITE, axis="y", tag="spin:tray")
        out += p.box((8, 8, 3), (206, y - 6, TABLE + 12), p.YELLOW)
    # Up-looking camera with its ring light.
    out += p.box((36, 36, 20), (-60, 60, TABLE - 2), p.BLACK) + p.cyl(11, 10, (-60, 60, TABLE + 12), p.CHARCOAL)
    out += p.cyl(7, 1, (-60, 60, TABLE + 17.5), (0.05, 0.1, 0.35))
    for k in range(10):
        import math
        a = k / 10 * math.tau
        out += p.ball(1.8, (-60 + 15 * math.cos(a), 60 + 15 * math.sin(a), TABLE + 10), p.WHITE, tag="glow:nozzle")
    # Nozzle rack.
    out += p.box((30, 110, 14), (-70, 160, TABLE - 5), p.ALU_DARK)
    for i in range(4):
        y = 122 + i * 26
        out += p.cyl(4, 14, (-70, y, TABLE + 9), p.BRASS) + p.cyl(1 + i * 0.6, 6, (-70, y, TABLE + 19), p.STEEL)
    # Vacuum pump, solenoid and tubing, electronics.
    out += p.cyl(24, 60, (-55, -105, base + 33), p.CHARCOAL, axis="x") + p.box((30, 44, 34), (-5, -105, base + 24), p.ALU)
    out += p.box((24, 14, 22), (35, -110, base + 18), p.BLUE) + p.belt([(35, -104, base + 32), (60, -90, base + 40), (sx - 30, sy - 20, 40)], width=4, thickness=4, color=p.WHITE)
    out += p.box((150, 118, 3), (215, -122, base + 8), p.CHARCOAL) + p.smoothieboard((215, -122, base + 15), rot_z=0)
    out += p.estop((-84, y0 - 14, base + 30))
    # Control panel standing on the front edge of the base plate, right of the stop button.
    out += panel.control_panel((120, y0 - 6, base - 7 + 44), 340, 88, ["VACUUM", "FEEDERS", "LIGHT", "CAMERA"])
    return out


def build(definition: dict) -> dict:
    return merge(definition, {"frame": frame(), "head": head()})
