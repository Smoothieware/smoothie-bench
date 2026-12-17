"""Trotec Speedy 400 (Trotec Laser, Austria, US plant in Plymouth, Michigan): a floor-standing CO2 laser with a 1016 x 610 mm
work area, up to 120 W, a motorised table and a white and red cabinet with a large lid.

Sources: Trotec's published specifications (working area 1016 x 610 mm; machine 1428 x 952 x 1050 mm; about 300 kg; engraving
speed up to 4.3 m/s; 60 to 120 W CO2). The Z travel (305 mm) is from memory, not confirmed."""
from derive import Spec
from models import laser_cabinet as L

C = L.Laser(fascia="speedy", wide=1016.0, deep=610.0, z_max=305.0, margin_x=206.0, front=120.0, back=145.0, drop=80.0, top=150.0, sill=-110.0, legs=520.0,
            case=(0.93, 0.93, 0.94), accent=(0.8, 0.02, 0.07), window=(0.9, 0.45, 0.0, 0.22))

SPEC = Spec(
    base="laser_co2_600",
    template_id="trotec_speedy_400",
    name="Trotec Speedy 400",
    description="Trotec Speedy 400: floor-standing 100 W CO2 laser with a 1016 x 610 mm work area and a motorised table.",
    comment="Trotec Speedy 400, floor-standing CO2 laser, 1016 x 610 mm work area, 100 W. One board.",
    axes={
        "x": {"max": "1016.0", "max_speed": "1000.0", "max_acceleration": "8000.0"},
        "y": {"max": "610.0", "max_speed": "1000.0", "max_acceleration": "8000.0"},
        "z": {"max": "305.0"},
    },
    power_on_positions="[[0, 813.0], [1, 203.0], [2, 20.0]]",
    replace=L.laser_replacements(C, 100.0),
)


def build(definition: dict) -> dict:
    return L.build(definition, C)


CATALOGUE = {
    "name": "Trotec Speedy 400", "subcategory": "lasers",
    "blurb": "The Trotec Speedy 400: a floor-standing 100 W CO2 laser with a 1016 x 610 mm work area and engraving up to 4.3 m/s.",
    "tags": ["laser", "co2", "cutter", "engraver", "trotec", "speedy"], "mass_g": 300000, "places": "f", "class": "standalone",
    "color": "#ececee", "accent": "#cc0511",
}
