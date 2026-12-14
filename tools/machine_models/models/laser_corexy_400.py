"""Enclosed CoreXY diode laser: honeycomb bed, 10 W module with air assist, smoked orange lid, exhaust fan."""
import parts as p
from models import corexy_frame as f

TRAVEL = (400.0, 400.0)
ACCENT = p.CHARCOAL


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    plate = p.box((wide + 20, deep + 20, 4), (wide / 2, deep / 2, -16), p.ALU_DARK)
    # Honeycomb: thin ribs in three directions would be heavy; two crossed sets of vanes read the same.
    for i in range(int(wide // 16) + 1):
        plate += p.box((1.2, deep + 10, 12), (i * 16, deep / 2, -8), p.STEEL)
    for i in range(int(deep // 16) + 1):
        plate += p.box((wide + 10, 1.2, 12), (wide / 2, i * 16, -8), p.ALU)
    for x, y, size in ((wide / 2, -12, (wide + 24, 8, 16)), (wide / 2, deep + 12, (wide + 24, 8, 16)), (-12, deep / 2, (8, deep + 16, 16)), (wide + 12, deep / 2, (8, deep + 16, 16))):
        plate += p.box(size, (x, y, -8), p.ALU)
    bed = f.moving_platform(TRAVEL, plate, ACCENT)
    head = p.box((42, 42, 74), (0, -24, 75), p.BLUE) + p.box((44, 44, 6), (0, -24, 115), p.BLACK)
    for i in range(7):
        head += p.box((46, 1.6, 52), (0, -42 + i * 6, 80), p.ALU_DARK)
    head += p.fan((0, -24, 124), axis="z", size=38, tag="spin:laser")
    head += p.cyl(11, 20, (0, -24, 28), p.ALU_DARK) + p.cyl(7, 8, (0, -24, 14), p.BRASS) + p.cyl(2, 3, (0, -24, 9), (0.2, 0.4, 0.9), tag="glow:laser")
    head += p.cyl(0.5, 8, (0, -24, 4), (0.1, 0.3, 1.0, 0.7), tag="glow:laser")
    head += p.cyl(2, 60, (14, -24, 40), p.BRASS) + p.cyl(2, 22, (7, -24, 12), p.BRASS, rot=(0, 55, 0))
    extra = p.fan((wide / 2, deep + 112, -120), axis="y", size=120, tag="spin:laser")
    extra += p.cyl(55, 14, (wide / 2, deep + 124, -120), (0.25, 0.27, 0.3), axis="y")
    # Orange safety window in front.
    extra += p.panel((wide + 150, 4, 230), (wide / 2, -87, 20), (0.9, 0.3, 0.02, 0.22))
    extra += p.box((90, 10, 12), (wide / 2, -95, 120), p.ALU)
    extra += p.box((34, 4, 24), (-60, -92, -250), p.YELLOW) + p.box((6, 5, 16), (-60, -93, -250), p.BLACK)
    return f.build(definition, TRAVEL, head, bed, extra, ACCENT, depth_below=330, panel_buttons=["AIR", "EXHAUST", "LIGHT", "LASER"])
