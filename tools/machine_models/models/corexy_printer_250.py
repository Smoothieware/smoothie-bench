"""Enclosed CoreXY FDM printer: heated PEI bed on twin Z screws, direct-drive extruder, spool on the side."""
import parts as p
from models import corexy_frame as f

TRAVEL = (250.0, 250.0)
ACCENT = p.RED


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    plate = p.box((wide + 10, deep + 10, 3), (wide / 2, deep / 2, -1.5), p.PEI)
    plate += p.box((wide + 4, deep + 4, 2), (wide / 2, deep / 2, -4), (0.8, 0.12, 0.01), tag="glow:bed_heater")
    plate += p.box((wide + 16, deep + 16, 5), (wide / 2, deep / 2, -8), p.ALU)
    plate += p.screws([(x, y, -4.5) for x in (3, wide - 3) for y in (3, deep - 3)])
    bed = f.moving_platform(TRAVEL, plate, ACCENT)
    # Direct drive: motor and gear housing above the hot end.
    head = p.hotend((0, -14, 0))
    head += p.box((44, 26, 40), (0, -10, 84), p.BLACK) + p.motor((10, -24, 86), shaft="y", direction=1, size=36, length=22, pulley=False)
    head += p.cyl(9, 6, (-10, -25, 86), p.BRASS, axis="y", tag="spin:extruder") + p.cyl(3, 24, (0, -12, 112), p.WHITE)
    head += p.box((24, 3, 14), (0, -30, 62), ACCENT)
    side = wide + 85 + 55
    extra = p.box((46, 12, 12), (side - 26, deep / 2, 60), p.ALU_DARK) + p.cyl(5, 80, (side, deep / 2, 60), p.STEEL, axis="x")
    extra += p.spool((side + 4, deep / 2, 60), axis="x", radius=100, width=66, color=p.ORANGE, tag="spin:extruder")
    extra += p.belt([(side, deep / 2, 160), (wide, deep / 2, 235), (wide / 2, deep / 2, 245)], width=3, thickness=3, color=p.WHITE, plane="y")
    return f.build(definition, TRAVEL, head, bed, extra, ACCENT, panel_buttons=["BED", "LIGHT", "FAN", "PAUSE"])
