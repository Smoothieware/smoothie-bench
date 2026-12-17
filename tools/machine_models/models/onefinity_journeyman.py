"""Onefinity Journeyman (Onefinity CNC, Canada, assembled in the USA): a 4 x 3 ft hobby and small-shop CNC router with a
1222 x 816 mm cutting area, a steel frame on two Y rails, a Makita RT0701C trim router and 133 mm of Z travel (X-50).

Sources: Onefinity's published specifications (cutting area 48 1/8 x 32 1/8 in; Z 5.25 in on the X-50, 6.25 in on the Pro;
Makita RT0701C). The axis speeds are the generic router's. Joint zero: tool over the back-left corner, head up."""
from derive import Spec
from models import gantry_router as G

R = G.Router(round_rails=True, wide=1222.0, deep=816.0, zt=133.0, drop=170.0, body=(0.10, 0.10, 0.11), accent=(0.78, 0.10, 0.10), tool_r=45.0, tool_h=210.0, shoe=58.0)

SPEC = Spec(
    base="router_1300",
    template_id="onefinity_journeyman",
    name="Onefinity Journeyman",
    description="Onefinity Journeyman: 1222 x 816 x 133 mm CNC router with a Makita RT0701C trim router.",
    comment="Onefinity Journeyman (X-50), CNC router, 1222 x 816 x 133 mm. One board.",
    axes={"x": {"max": "1222.0"}, "y": {"max": "816.0"}, "z": {"min": "-133.0"}},
    power_on_positions="[[0, 611.0], [1, 408.0], [2, -66.0]]",
    replace=G.spec_edits(R, 30000.0, 1100.0, (611.0, -1700.0, 1000.0)),
)


def build(definition: dict) -> dict:
    return G.build(definition, R)


CATALOGUE = {
    "name": "Onefinity Journeyman", "subcategory": "routers",
    "blurb": "The Onefinity Journeyman: a 4 x 3 ft CNC router with a 1222 x 816 x 133 mm cutting area and a Makita trim router.",
    "tags": ["router", "cnc", "onefinity", "journeyman", "hobby"], "mass_g": 100000, "places": "f", "class": "standalone",
    "color": "#26272b", "accent": "#c71a1a",
}
