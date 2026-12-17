"""Carbide 3D Shapeoko 5 Pro, 2 x 2 ft model (Carbide 3D, USA): a belt and ball-screw desktop CNC router with a 623 x 623 mm
cutting area, 155 mm of Z travel, a black anodised frame and the Carbide Compact Router.

Sources: Carbide 3D's published specifications (cutting area about 623 x 623 mm for the 2 x 2; Z travel 155 mm; 65 mm spindle
mount; footprint 35.5 x 35 x 21 in). The router power (710 W, 30,000 rpm) is the Compact Router's; the axis speeds are
the generic router's, not Carbide 3D's figures. Joint zero: tool over the back-left corner of the cutting area, head up."""
from derive import Spec
from models import gantry_router as G

R = G.Router(hybrid_table=True, wide=623.0, deep=623.0, zt=155.0, drop=90.0, body=(0.06, 0.065, 0.075), accent=(0.92, 0.38, 0.06), tool_r=42.0, tool_h=200.0, shoe=55.0)

SPEC = Spec(
    base="router_1300",
    template_id="shapeoko_5_pro",
    name="Shapeoko 5 Pro",
    description="Carbide 3D Shapeoko 5 Pro 2 x 2: 623 x 623 x 155 mm CNC router with the Carbide Compact Router.",
    comment="Carbide 3D Shapeoko 5 Pro (2 x 2 ft), desktop CNC router, 623 x 623 x 155 mm. One board.",
    axes={"x": {"max": "623.0"}, "y": {"max": "623.0"}, "z": {"min": "-155.0"}},
    power_on_positions="[[0, 311.0], [1, 311.0], [2, -77.0]]",
    replace=G.spec_edits(R, 30000.0, 710.0, (311.0, -1100.0, 700.0)),
)


def build(definition: dict) -> dict:
    return G.build(definition, R)


CATALOGUE = {
    "name": "Shapeoko 5 Pro", "subcategory": "routers",
    "blurb": "The Carbide 3D Shapeoko 5 Pro (2 x 2 ft): a desktop CNC router with a 623 x 623 x 155 mm cutting area.",
    "tags": ["router", "cnc", "carbide 3d", "shapeoko", "desktop"], "mass_g": 60000, "places": "f", "class": "standalone",
    "color": "#1b1c20", "accent": "#eb610f",
}
