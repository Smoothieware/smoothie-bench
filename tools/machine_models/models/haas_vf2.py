"""Haas VF-2 (Haas Automation, USA): the best-selling vertical machining centre. 762 x 406 x 508 mm travels, a 914 x 356 mm
T-slot table, a 12,000 rpm 22 kW inline spindle, a 20-pocket side-mount tool changer and a full sheet-metal enclosure with a
pendant on the front right.

Sources: Haas's published VF-2 specification (travels 30 x 16 x 20 in; table 36 x 14 in; 30 hp, 12,000 rpm; 20+1 side-mount
changer; about 3,500 kg). The Smoothie axis speeds are limited to what the board can step (250 mm/s), not the real 25 m/min
rapids. Joint zero: tool over the back-left corner of the work area, head up."""
from derive import Spec
from models import vmc as V

C = V.Vmc(tx=762.0, ty=406.0, tz=508.0, tw=914.0, td=356.0, floor_to_table=1020.0, spindle_r=70.0, spindle_h=300.0, col_half=520.0,
          col_depth=700.0, body=(0.86, 0.87, 0.88), accent=(0.78, 0.06, 0.10), door=(0.04, 0.04, 0.05), slots=20, slot_radius=330.0, tslot_pitch=70.0)

SPEC = Spec(
    base="mill_atc_300",
    template_id="haas_vf2",
    name="Haas VF-2",
    description="Haas VF-2 vertical machining centre: 762 x 406 x 508 mm travels, 12,000 rpm spindle and a 20-pocket tool changer.",
    comment="Haas VF-2 (Haas Automation), vertical machining centre, 762 x 406 x 508 mm. One board.",
    axes={
        "x": {"max": "762.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
        "y": {"max": "406.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
        "z": {"min": "-508.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
    },
    actuators={0: {"steps_per_unit": "200.0"}, 1: {"steps_per_unit": "200.0"}, 2: {"steps_per_unit": "200.0"}},
    power_on_positions="[[0, 381.0], [1, 203.0], [2, -254.0]]",
    replace=V.spec_edits(C, 12000.0, 22400.0, (0.0, -2600.0, 1500.0, 55.0)) + V.atc_edits(C),
)


def build(definition: dict) -> dict:
    return V.build(definition, C)


CATALOGUE = {
    "name": "Haas VF-2", "subcategory": "mills",
    "blurb": "The Haas VF-2 vertical machining centre: 762 x 406 x 508 mm travels, a 12,000 rpm spindle and a 20-pocket tool changer.",
    "tags": ["mill", "cnc", "vmc", "haas", "vf-2", "tool changer"], "mass_g": 3500000, "places": "f", "class": "standalone",
    "color": "#dcdde0", "accent": "#c70f1a",
}
