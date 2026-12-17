"""Epilog Zing 24 (Epilog Laser, USA): a desktop CO2 laser engraver and cutter, 610 x 305 mm work area, up to 60 W, with a
hinged lid, a front window and the exhaust at the back.

Sources: Epilog's published specifications (work area 24 x 12 in; maximum material height 7.75 in; 30 to 60 W tubes).
The outer size is an estimate (about 940 x 740 x 390 mm); Epilog's figure was not found. Legacy model."""
from derive import Spec
from models import laser_cabinet as L

C = L.Laser(fascia="zing", wide=610.0, deep=305.0, z_max=197.0, margin_x=165.0, front=150.0, back=146.0, drop=80.0, top=110.0, sill=-60.0,
            case=(0.80, 0.81, 0.83), accent=(0.1, 0.35, 0.6), window=(0.8, 0.3, 0.02, 0.22))

SPEC = Spec(
    base="laser_co2_600",
    template_id="epilog_zing_24",
    name="Epilog Zing 24",
    description="Epilog Zing 24: desktop 60 W CO2 laser with a 610 x 305 mm work area and 197 mm Z travel.",
    comment="Epilog Zing 24 (Epilog Laser), desktop CO2 laser, 610 x 305 mm work area, 60 W. One board.",
    axes={
        "x": {"max": "610.0", "max_speed": "1000.0", "max_acceleration": "5000.0"},
        "y": {"max": "305.0", "max_speed": "1000.0", "max_acceleration": "5000.0"},
        "z": {"max": "197.0"},
    },
    power_on_positions="[[0, 457.0], [1, 152.0], [2, 20.0]]",
    replace=L.laser_replacements(C, 60.0),
)


def build(definition: dict) -> dict:
    return L.build(definition, C)


CATALOGUE = {
    "name": "Epilog Zing 24", "subcategory": "lasers",
    "blurb": "The Epilog Zing 24: a desktop CO2 laser with a 610 x 305 mm work area, up to 60 W and a 197 mm Z travel.",
    "tags": ["laser", "co2", "cutter", "engraver", "epilog", "zing"], "mass_g": 60000, "places": "s", "class": "desktop",
    "color": "#c9ccd1", "accent": "#1a5a99",
}
