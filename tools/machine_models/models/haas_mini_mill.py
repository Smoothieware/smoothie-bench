"""Haas Mini Mill (Haas Automation, USA): a compact vertical machining centre with 406 x 356 x 381 mm travels, a 914 x 305 mm
table, an 8,000 rpm spindle, a 10-pocket tool changer and a full enclosure.

The Mini Mill service manual describes the umbrella shuttle and ten-pocket
sensor layout. The 240 mm radius is synthetic. See documentation/tool-changes.md.

Sources: Haas's published Mini Mill specification (travels 16 x 14 x 15 in; table about 36 x 12 in; 8,000 rpm, CAT-40;
10-pocket changer). The weight (about 1,500 kg) and the table size are approximate. Smoothie axis speeds are limited to what
the board can step. Joint zero: tool over the back-left corner of the work area, head up."""
from derive import Spec
from models import vmc as V

C = V.Vmc(tx=406.0, ty=356.0, tz=381.0, tw=914.0, td=305.0, floor_to_table=1000.0, spindle_r=62.0, spindle_h=260.0, col_half=420.0,
          col_depth=560.0, body=(0.86, 0.87, 0.88), accent=(0.78, 0.06, 0.10), slots=10, slot_radius=240.0, tslot_pitch=76.0)

SPEC = Spec(
    base="mill_atc_300",
    template_id="haas_mini_mill",
    name="Haas Mini Mill",
    description="Haas Mini Mill vertical machining centre: 406 x 356 x 381 mm travels, 8,000 rpm spindle and a 10-pocket tool changer.",
    comment="Haas Mini Mill (Haas Automation), vertical machining centre, 406 x 356 x 381 mm. One board.",
    axes={
        "x": {"max": "406.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
        "y": {"max": "356.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
        "z": {"min": "-381.0", "max_speed": "250.0", "max_acceleration": "3000.0"},
    },
    actuators={0: {"steps_per_unit": "200.0"}, 1: {"steps_per_unit": "200.0"}, 2: {"steps_per_unit": "200.0"}},
    power_on_positions="[[0, 203.0], [1, 178.0], [2, -190.0]]",
    replace=V.spec_edits(C, 8000.0, 5600.0, (0.0, -2100.0, 1300.0, 55.0)) + V.atc_edits(C),
)


def build(definition: dict) -> dict:
    return V.build(definition, C)


CATALOGUE = {
    "name": "Haas Mini Mill", "subcategory": "mills",
    "blurb": "The Haas Mini Mill: a compact enclosed vertical machining centre, 406 x 356 x 381 mm travels, 8,000 rpm and a 10-pocket changer.",
    "tags": ["mill", "cnc", "vmc", "haas", "mini mill", "tool changer"], "mass_g": 1500000, "places": "f", "class": "standalone",
    "color": "#dcdde0", "accent": "#c70f1a",
}
