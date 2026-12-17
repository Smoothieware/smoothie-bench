"""Glowforge Pro (Glowforge, USA): a white desktop CO2 laser with a 45 W tube, a 495 x 279 mm work area, a camera in the
lid and a front pass-through slot.

Sources: Glowforge's published specifications (printable area about 11 x 19.5 in; outer 965 x 527 x 210 mm; 25 kg; 45 W).
The real machine focuses automatically and has a motorised bed only for focus, so Z travel here is 50 mm."""
from derive import Spec
from models import laser_cabinet as L

C = L.Laser(wide=495.0, deep=279.0, z_max=50.0, margin_x=235.0, front=70.0, back=123.0, drop=40.0, top=120.0, sill=-40.0,
            case=(0.92, 0.92, 0.9), accent=(0.78, 0.8, 0.82), window=(0.05, 0.05, 0.06, 0.55), pass_through=True)

SPEC = Spec(
    base="laser_co2_600",
    template_id="glowforge_pro",
    name="Glowforge Pro",
    description="Glowforge Pro: desktop 45 W CO2 laser with a 495 x 279 mm work area, camera and pass-through slot.",
    comment="Glowforge Pro (Glowforge), desktop CO2 laser, 495 x 279 mm work area, 45 W. One board.",
    axes={
        "x": {"max": "495.0", "max_speed": "340.0", "max_acceleration": "4000.0"},
        "y": {"max": "279.0", "max_speed": "340.0", "max_acceleration": "4000.0"},
        "z": {"max": "50.0"},
    },
    power_on_positions="[[0, 387.0], [1, 108.0], [2, 20.0]]",
    replace=L.laser_replacements(C, 45.0),
)


def build(definition: dict) -> dict:
    return L.build(definition, C)


CATALOGUE = {
    "name": "Glowforge Pro", "subcategory": "lasers",
    "blurb": "The Glowforge Pro: a desktop 45 W CO2 laser cutter with a 495 x 279 mm work area and a pass-through slot.",
    "tags": ["laser", "co2", "cutter", "engraver", "glowforge"], "mass_g": 25000, "places": "s", "class": "desktop",
    "color": "#e9e9e4", "accent": "#c7ccd1",
}
