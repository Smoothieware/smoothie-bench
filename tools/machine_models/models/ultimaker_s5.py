"""Ultimaker S5 (UltiMaker, Netherlands/US): enclosed dual-extrusion H-bot printer with a 330 x 240 x 300 mm heated glass
bed, a swappable print-core head, 2.85 mm filament and a 4.7 inch touch screen on the front.

Sources: UltiMaker's S5 data sheet (build 330 x 240 x 300 mm with one head; outer 495 x 585 x 780 mm with the spool holder;
0.4 mm print cores; 2.85 mm filament; heated glass bed). The H-bot has the same linear motor-to-axis map as CoreXY.
Temperature limits are from the data sheet as remembered and not re-checked. Joint zero: nozzle at the front-left corner."""
import parts as p
from derive import Spec
from models import corexy_frame as f

TRAVEL = (330.0, 240.0)
BLUE = (0.05, 0.28, 0.62)
STEELGREY = (0.62, 0.64, 0.67)

SPEC = Spec(
    base="corexy_printer_250",
    template_id="ultimaker_s5",
    name="Ultimaker S5",
    description="UltiMaker S5: enclosed H-bot printer, 330 x 240 x 300 mm, swappable 0.4 mm print core, 2.85 mm filament, heated glass bed.",
    comment="Ultimaker S5 (UltiMaker), enclosed H-bot FDM printer, 330 x 240 x 300 mm, 2.85 mm filament. One board.",
    axes={
        "x": {"max": "330.0", "max_speed": "300.0", "max_acceleration": "3000.0"},
        "y": {"max": "240.0", "max_speed": "300.0", "max_acceleration": "3000.0"},
        "z": {"max": "300.0", "max_speed": "10.0", "max_acceleration": "200.0"},
    },
    actuators={0: {"steps_per_unit": "80.0"}, 1: {"steps_per_unit": "80.0"}, 3: {"steps_per_unit": "369.0"}},
    power_on_positions="[[0, 285.0], [1, 45.0], [2, 20.0], [3, 0.0]]",
    replace=[
        ("max_temp_c = 280.0", "max_temp_c = 280.0"),
        ("max_temp_c = 120.0", "max_temp_c = 140.0"),
        ("filament_diameter_mm = 1.75", "filament_diameter_mm = 2.85"),
        ("footprint = { box = { size = [250.0, 250.0, 6.0] } }", "footprint = { box = { size = [330.0, 240.0, 3.0] } }"),
        ("offset = { translation = [125.0, -350.0, 250.0], rotation_euler_deg = [60.0, 0.0, 0.0] }", "offset = { translation = [165.0, -460.0, 300.0], rotation_euler_deg = [60.0, 0.0, 0.0] }"),
    ],
)


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    plate = p.box((wide + 4, deep + 4, 3), (wide / 2, deep / 2, -1.5), (0.55, 0.75, 0.78, 0.55))  # glass plate
    plate += p.box((wide + 4, deep + 4, 2), (wide / 2, deep / 2, -4.5), (0.8, 0.12, 0.01), tag="glow:bed_heater")
    plate += p.box((wide + 16, deep + 16, 5), (wide / 2, deep / 2, -9), p.ALU)
    plate += p.box((60, 6, 4), (wide / 2, -6, 1), STEELGREY) + p.box((60, 6, 4), (wide / 2, deep + 6, 1), STEELGREY)  # clips
    bed = f.moving_platform(TRAVEL, plate, BLUE)
    head = p.box((70, 26, 60), (0, -4, 62), STEELGREY) + p.box((50, 6, 30), (0, -20, 72), p.BLACK)
    head += p.box((24, 8, 26), (-26, -30, 20), BLUE) + p.box((24, 8, 26), (26, -30, 20), BLUE, tag="spin:part_fan")
    head += p.cyl(8, 36, (0, 0, 10), p.ALU_DARK) + p.cyl(3.5, 3, (0, 0, 3), p.BRASS) + p.cyl(1.2, 2, (0, 0, 0.8), p.BRASS)  # print core and nozzle
    head += p.cyl(6, 24, (0, 0, 40), p.ALU) + p.box((12, 6, 18), (0, 12, 38), (0.4, 0.05, 0.03), tag="glow:hotend")
    head += p.cyl(4, 14, (0, 6, 100), p.STEEL, axis="y") + p.cyl(1.6, 80, (0, 6, 150), p.WHITE)
    side = wide + 85 + 40
    extra = p.box((60, 16, 30), (side - 20, deep / 2, 160), STEELGREY)
    for dz in (0, 110):
        extra += p.cyl(5, 80, (side, deep / 2, 160 + dz * 0.5), p.STEEL, axis="x")
    extra += p.spool((side + 8, deep / 2, 160), axis="x", radius=100, width=66, color=BLUE, tag="spin:extruder")
    extra += p.spool((side + 8, deep / 2, 270), axis="x", radius=100, width=66, color=p.ORANGE)
    return f.build(definition, TRAVEL, head, bed, extra, BLUE)


CATALOGUE = {
    "name": "Ultimaker S5", "subcategory": "printers",
    "blurb": "The UltiMaker S5: an enclosed dual-extrusion printer with a 330 x 240 x 300 mm glass bed and 2.85 mm filament.",
    "tags": ["printer", "3d print", "fdm", "ultimaker", "enclosed", "s5"], "compat": ["spool:2.85"], "mass_g": 20600, "places": "f",
    "extruder": True, "class": "desktop", "color": "#0d4a9e", "accent": "#a0a4aa", "heated": True,
}
