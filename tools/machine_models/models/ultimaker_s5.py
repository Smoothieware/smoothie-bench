"""Ultimaker S5 (UltiMaker, Netherlands/US): enclosed dual-extrusion crossed-rod printer with a 330 x 240 x 300 mm heated glass
bed, a swappable print-core head, 2.85 mm filament and a 4.7 inch touch screen on the front.

Sources: UltiMaker's S5 data sheet (build 330 x 240 x 300 mm with one head; outer 495 x 585 x 780 mm with the spool holder;
0.4 mm print cores; 2.85 mm filament; heated glass bed). The bench retains a CoreXY drive approximation and one active core. Joint zero: nozzle at the front-left corner."""
import parts as p
from derive import Spec
from models.common import merge, prismatic, xyz_limits

TRAVEL = (330.0, 240.0)
BLUE = (0.05, 0.28, 0.62)
STEELGREY = (0.62, 0.64, 0.67)

SPEC = Spec(
    base="corexy_printer_250",
    template_id="ultimaker_s5",
    name="Ultimaker S5",
    description="UltiMaker S5: enclosed crossed-rod printer, 330 x 240 x 300 mm, swappable 0.4 mm print core, 2.85 mm filament, heated glass bed.",
    comment="Ultimaker S5 (UltiMaker), enclosed crossed-rod FDM printer, 330 x 240 x 300 mm, 2.85 mm filament. One board.",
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
    frame = p.box((495, 450, 82), (165, 140, -402), p.WHITE)
    frame += p.display((165, -90, -401), size=(106, 10, 55))
    frame += p.box((495, 14, 556), (165, 358, -83), p.WHITE)
    frame += p.box((495, 26, 55), (165, -72, 167), p.WHITE)
    beam, cross = [], []
    for side in (-1, 1):
        x = 165 + side*240
        frame += p.box((15, 450, 556), (x, 140, -83), p.WHITE)
        frame += p.box((229, 5, 500), (165+side*116, -83, -111), (0.36,0.53,0.65,0.18))
        frame += p.box((12, 18, 82), (165+side*14, -94, -89), STEELGREY)
        for z in (-312, 92):
            frame += p.box((24, 12, 38), (165+side*220, -87, z), p.CHARCOAL)
        rail_x, rail_y = 165+side*209, 120+side*178
        frame += p.cyl(5, 410, (rail_x, 130, 84), p.STEEL, axis="y")
        frame += p.cyl(5, 460, (165, rail_y, 110), p.STEEL, axis="x")
        beam += p.box((24, 42, 34), (rail_x, 0, 84), p.BLACK)
        cross += p.box((42, 24, 34), (0, rail_y, 110), p.BLACK)
        guide = 165 + side*125
        frame += p.cyl(10, 420, (guide, 320, -150), p.STEEL)
        plate += p.cyl(18, 44, (guide, 320, -29), STEELGREY)
        plate += p.box((24, 330, 18), (guide, 162, -20), STEELGREY)
        frame += p.cyl(11, 92, (guide, 411, -175), p.BLACK, axis="y")
        frame += p.spool((guide, 411, -175), axis="y", radius=100, width=66, color=BLUE if side<0 else p.ORANGE)
        frame += p.box((54, 38, 72), (guide, 384, 55), p.CHARCOAL)
    frame += p.lead_screw("z", 420, (165, 320, -150), radius=7, tag="turn:joint_z:45")
    plate += p.box((282, 38, 29), (165, 320, -26), STEELGREY)
    beam += p.cyl(4, 428, (165, 0, 84), p.STEEL, axis="x")
    cross += p.cyl(4, 372, (0, 120, 110), p.STEEL, axis="y")
    head = p.box((76, 62, 90), (9, 0, 77), p.WHITE)
    head += p.fan((9, -34, 62), size=42, tag="spin:part_fan")
    for x, lift in ((0, 0), (18, 3)):
        head += p.cyl(1, 4, (x, 0, 2+lift), p.BRASS)
        head += p.cyl(7, 31, (x, 0, 19.5+lift), p.STEEL)
        head += p.cyl(6, 12, (x, 0, 128), BLUE)
        head += p.cyl(3, 70, (x, 0, 169), p.WHITE)
    rod = prismatic("cross_x", "frame", (1,0,0), {"solver_output":{"joint":"x"}})
    tree = merge(definition, {"frame":frame, "y_carriage":beam, "cross_rod":cross,
                              "printhead":head, "bed":plate}, links=[("cross_rod","cross_x")], joints=[rod])
    return xyz_limits(definition, tree)


CATALOGUE = {
    "name": "Ultimaker S5", "subcategory": "printers",
    "blurb": "The UltiMaker S5: an enclosed dual-extrusion printer with a 330 x 240 x 300 mm glass bed and 2.85 mm filament.",
    "tags": ["printer", "3d print", "fdm", "ultimaker", "enclosed", "s5"], "compat": ["spool:2.85"], "mass_g": 20600, "places": "f",
    "extruder": True, "class": "desktop", "color": "#0d4a9e", "accent": "#a0a4aa", "heated": True,
}
