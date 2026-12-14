"""Tormach PCNC 1100 Series 3 (Tormach, USA): a personal CNC knee mill on a steel stand with 457 x 241 x 413 mm travels, a
864 x 241 mm table, an R8 spindle at 100 to 5,140 rpm and a manual tool change. Open frame with a chip tray.

Sources: Tormach's knowledge base, Series 3 specification (travels 18 x 9.5 x 16.5 in; spindle 100-5,140 rpm, 1.5 hp max; rapids
110 ipm X and Y, 90 ipm Z; table 34 x 9.5 in with three 5/8 in T-slots; 500 lb table load; spindle centre to column 11 in;
about 680 kg). Joint zero: tool over the back-left corner of the work area, head up."""
from derive import Spec
from models import vmc as V

C = V.Vmc(tx=457.0, ty=241.0, tz=413.0, tw=864.0, td=241.0, floor_to_table=900.0, spindle_r=45.0, spindle_h=200.0, col_half=230.0,
          col_depth=380.0, body=(0.22, 0.24, 0.27), accent=(0.55, 0.57, 0.60), door=(0.04, 0.04, 0.05), enclosure=False, tslot_pitch=60.3)

SPEC = Spec(
    base="mill_3axis_300",
    template_id="tormach_pcnc_1100",
    name="Tormach PCNC 1100",
    description="Tormach PCNC 1100 Series 3 personal CNC mill: 457 x 241 x 413 mm travels, R8 spindle to 5,140 rpm, manual tool change.",
    comment="Tormach PCNC 1100 Series 3 (Tormach), personal CNC knee mill, 457 x 241 x 413 mm. One board.",
    axes={
        "x": {"max": "457.0", "max_speed": "46.0", "max_acceleration": "500.0"},
        "y": {"max": "241.0", "max_speed": "46.0", "max_acceleration": "500.0"},
        "z": {"min": "-413.0", "max_speed": "38.0", "max_acceleration": "500.0"},
    },
    power_on_positions="[[0, 228.0], [1, 120.0], [2, -206.0]]",
    replace=V.spec_edits(C, 5140.0, 1100.0, (0.0, -1500.0, 1100.0, 55.0)),
)


def build(definition: dict) -> dict:
    return V.build(definition, C)


CATALOGUE = {
    "name": "Tormach PCNC 1100", "subcategory": "mills",
    "blurb": "The Tormach PCNC 1100 Series 3: a personal CNC knee mill with an R8 spindle to 5,140 rpm and 457 x 241 x 413 mm travels.",
    "tags": ["mill", "cnc", "tormach", "pcnc", "1100"], "mass_g": 680000, "places": "f", "class": "standalone",
    "color": "#383c44", "accent": "#8c9099",
}
