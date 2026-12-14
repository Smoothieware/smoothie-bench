"""Original Prusa Core One (Prusa Research): enclosed CoreXY printer with a 250 x 220 x 270 mm build volume, an orange and
black sheet-steel body with transparent panels, a Nextruder head and an LCD on the front.

Sources: Prusa's product page (build 250 x 220 x 270 mm; outer 415 x 444 x 555 mm; 22.5 kg; nozzle 290 C, bed 120 C,
chamber up to 55 C passive). Joint zero: nozzle at the front-left corner of the plate, plate at its highest."""
import parts as p
from derive import Spec
from models import corexy_frame as f

TRAVEL = (250.0, 220.0)
ORANGE = (0.95, 0.30, 0.02)

SPEC = Spec(
    base="corexy_printer_250",
    template_id="prusa_core_one",
    name="Prusa Core One",
    description="Original Prusa Core One: enclosed CoreXY, 250 x 220 x 270 mm, Nextruder head, 290 C hot end and 120 C bed.",
    comment="Original Prusa Core One (Prusa Research), enclosed CoreXY FDM printer, 250 x 220 x 270 mm. One board.",
    axes={
        "x": {"max": "250.0", "max_speed": "400.0", "max_acceleration": "5000.0"},
        "y": {"max": "220.0", "max_speed": "400.0", "max_acceleration": "5000.0"},
        "z": {"max": "270.0", "max_speed": "20.0", "max_acceleration": "500.0"},
    },
    actuators={0: {"steps_per_unit": "100.0"}, 1: {"steps_per_unit": "100.0"}, 2: {"steps_per_unit": "400.0"}, 3: {"steps_per_unit": "830.0"}},
    power_on_positions="[[0, 235.0], [1, 15.0], [2, 20.0], [3, 0.0]]",
    replace=[
        ("max_temp_c = 280.0", "max_temp_c = 290.0"),
        ("footprint = { box = { size = [250.0, 250.0, 6.0] } }", "footprint = { box = { size = [250.0, 220.0, 2.0] } }"),
        ("offset = { translation = [125.0, -350.0, 250.0], rotation_euler_deg = [60.0, 0.0, 0.0] }", "offset = { translation = [125.0, -420.0, 260.0], rotation_euler_deg = [60.0, 0.0, 0.0] }"),
    ],
)


def build(definition: dict) -> dict:
    wide, deep = TRAVEL
    plate = p.box((wide + 4, deep + 4, 1.2), (wide / 2, deep / 2, -0.6), (0.30, 0.20, 0.03))
    plate += p.box((wide + 4, deep + 4, 2), (wide / 2, deep / 2, -4), (0.8, 0.12, 0.01), tag="glow:bed_heater")
    plate += p.box((wide + 16, deep + 16, 5), (wide / 2, deep / 2, -8), p.ALU)
    plate += p.screws([(x, y, -4.5) for x in (3, wide - 3) for y in (3, deep - 3)])
    bed = f.moving_platform(TRAVEL, plate, ORANGE)
    head = p.hotend((0, -14, 0))
    head += p.box((50, 28, 66), (0, -4, 72), ORANGE) + p.box((38, 6, 48), (0, -17, 74), p.CHARCOAL)
    head += p.motor((0, 14, 76), shaft="y", direction=1, size=36, length=20, pulley=False)
    head += p.cyl(4, 18, (0, -2, 112), p.STEEL, axis="y") + p.cyl(2, 60, (0, -2, 142), p.WHITE)
    head += p.box((14, 36, 22), (28, -20, 22), ORANGE, tag="spin:part_fan")
    side = wide + 85 + 40
    extra = p.box((46, 12, 12), (side - 22, deep / 2 + 20, 170), p.CHARCOAL) + p.cyl(5, 70, (side, deep / 2 + 20, 170), p.STEEL, axis="x")
    extra += p.spool((side + 4, deep / 2 + 20, 170), axis="x", radius=100, width=66, color=ORANGE, tag="spin:extruder")
    extra += p.belt([(side, deep / 2 + 20, 250), (wide, deep / 2, 235), (wide / 2, deep / 2, 245)], width=3, thickness=3, color=p.WHITE, plane="y")
    return f.build(definition, TRAVEL, head, bed, extra, ORANGE)


CATALOGUE = {
    "name": "Prusa Core One", "subcategory": "printers",
    "blurb": "The Original Prusa Core One: an enclosed CoreXY with a 250 x 220 x 270 mm build volume, 290 C nozzle and 120 C bed.",
    "tags": ["printer", "3d print", "fdm", "prusa", "corexy", "enclosed", "core one"], "compat": ["spool:1.75"], "mass_g": 22500, "places": "s",
    "extruder": True, "class": "desktop", "color": "#f26b1d", "accent": "#26282c", "heated": True,
}
