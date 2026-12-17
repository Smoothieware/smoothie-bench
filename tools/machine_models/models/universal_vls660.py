"""Universal Laser Systems VLS6.60 (ULS, USA): a free-standing 60 W CO2 laser platform with a motorised Z table and a large
front lid, on a steel stand.

Sources: ULS VLS platform spec sheet (60 W CO2, free-standing, motorised Z): work surface 32 x 18 in (813 x 457 mm), largest
part 37 x 23 x 9 in (Z 229 mm), outer size 44 x 39 x 36 in (1118 x 991 x 914 mm). The model's colours and stand are approximate.
Discontinued, successor VLS6.75."""
from derive import Spec
from models import laser_cabinet as L

C = L.Laser(fascia="vls", wide=813.0, deep=457.0, z_max=229.0, margin_x=160.0, front=150.0, back=240.0, drop=90.0, top=140.0, sill=-90.0, legs=440.0,
            case=(0.70, 0.72, 0.75), accent=(0.78, 0.0, 0.1), window=(0.9, 0.5, 0.0, 0.2))

SPEC = Spec(
    base="laser_co2_600",
    template_id="universal_vls660",
    name="Universal VLS6.60",
    description="Universal Laser Systems VLS6.60: free-standing 60 W CO2 laser with a 813 x 457 mm work area.",
    comment="Universal Laser Systems VLS6.60, free-standing CO2 laser, 813 x 457 mm work area, 60 W. One board.",
    axes={
        "x": {"max": "813.0", "max_speed": "800.0", "max_acceleration": "5000.0"},
        "y": {"max": "457.0", "max_speed": "800.0", "max_acceleration": "5000.0"},
        "z": {"max": "229.0"},
    },
    power_on_positions="[[0, 610.0], [1, 177.0], [2, 20.0]]",
    replace=L.laser_replacements(C, 60.0),
)


def build(definition: dict) -> dict:
    return L.build(definition, C)


CATALOGUE = {
    "name": "Universal VLS6.60", "subcategory": "lasers",
    "blurb": "The Universal Laser Systems VLS6.60: a free-standing 60 W CO2 laser with an 813 x 457 mm work area.",
    "tags": ["laser", "co2", "cutter", "engraver", "universal", "vls"], "mass_g": 160000, "places": "f", "class": "standalone",
    "color": "#b4b8bf", "accent": "#c70018",
}
