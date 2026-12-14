"""The A/C trunnion table carried by a moving Y table (used by the 5-axis trunnion mill and the hybrid)."""
import math

import parts as p
from models import mill_frame as m

# The pivot stays at part Y +150: the recorded five-axis kinematics test (bench_simulator kin_segments) is tied to it.
# The templates' a_pivot link origin must match.
PIVOT = (150.0, 150.0, -80.0)


def y_carriage(accent: tuple) -> list:
    """Table under the trunnion with its two bearing pedestals, the A drive on one side."""
    x, y, z = PIVOT
    out = p.t_slot_table((340, 220, 20), (150, y, -182), slots_along="x", pitch=60)
    for px in (36, 264):
        for dy in (-60, 60):
            out += p.rail_carriage("y", (px, y + dy, -207), width=34, length=48)
    for side in (-1, 1):
        sx = x + side * 128
        out += p.box((30, 90, 100), (sx, y, z - 40), accent) + p.cyl(30, 34, (sx, y, z), p.ALU, axis="x")
        out += p.screws([(sx + dx, y + dy, -170) for dx in (-9, 9) for dy in (-32, 32)], radius=4)
    out += p.motor((x + 146, y, z), shaft="x", direction=-1, size=56, length=55, pulley=False)
    out += p.cyl(24, 10, (x - 146, y, z), p.BRASS, axis="x")
    return out


def cradle(accent: tuple) -> list:
    """Hangs between the pedestals and tilts about the pivot (link origin)."""
    out = p.box((200, 130, 18), (0, 0, -62), p.ALU)
    for side in (-1, 1):
        out += p.box((18, 110, 78), (side * 103, 0, -28), p.ALU) + p.cyl(18, 24, (side * 108, 0, 0), p.STEEL, axis="x")
        out += p.screws([(side * 112.5, dy, -40) for dy in (-35, 35)], axis="x", radius=4)
    out += p.cyl(52, 20, (0, 0, -43), p.ALU_DARK) + p.motor((0, 0, -72), shaft="z", direction=1, size=56, length=50, pulley=False)
    return out


def c_table() -> list:
    """The rotary faceplate, its top 20 mm under the pivot."""
    out = p.cyl(75, 13, (0, 0, -26.5), p.STEEL) + p.cyl(12, 0.4, (0, 0, -19.8), p.BLACK)
    for angle in (0, 60, 120):
        out += p.box((144, 8, 0.5), (0, 0, -19.9), p.BLACK, rot=(0, 0, angle))
    for angle in range(0, 360, 30):
        a = math.radians(angle)
        out += p.cyl(2.6, 0.5, (66 * math.cos(a), 66 * math.sin(a), -19.8), p.BLACK)
    out += p.box((3, 14, 0.6), (0, 66, -19.7), p.RED)
    return out


def frame(accent: tuple) -> list:
    out = m.bed_frame(-172, 300, 250, 250, accent)
    out += p.extrusion("x", 490, (150, 87, -282), section=(40, 40))  # cross member carrying the columns
    out += m.columns(-100, 400, 62, -280, 245)
    out += m.beam(-100, 400, 74, 150)
    out += m.front_panel(-172, 300, 250, ["VACUUM", "COOLANT", "SPINDLE"])
    return out + m.control_box((60, 60, -420), screen=False) + m.vfd((250, 60, -420))
