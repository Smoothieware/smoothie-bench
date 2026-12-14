"""ShopBot PRSalpha 96-48 (ShopBot Tools, USA): a floor-standing production CNC router with a 105 x 49 in cutting area, 8 in
of Z travel, a steel box frame and a high-speed spindle. The gantry runs along the long X axis (2667 mm) and the carriage across
(Y, 1245 mm), the opposite of the generic router.

Sources: ShopBot's published specifications (cutting area 105 x 49 x 8 in; footprint 120 x 79 x 67 in; rapids 1,500 to 1,800 ipm).
The 5 hp 18,000 rpm spindle is a common option, not the only one, and the axis speeds are limited to what the board can step
(250 mm/s). Joint zero: tool over the front-left corner of the cutting area, head up."""
from derive import Spec
from models import gantry_router as G

R = G.Router(wide=1245.0, deep=2667.0, zt=203.0, drop=760.0, body=(0.16, 0.17, 0.19), accent=(0.92, 0.47, 0.06), tool_r=70.0, tool_h=300.0,
             shoe=90.0, heavy=True, rotate=True)

SPEC = Spec(
    base="router_1300",
    template_id="shopbot_prsalpha",
    name="ShopBot PRSalpha 96-48",
    description="ShopBot PRSalpha 96-48 production CNC router: 2667 x 1245 x 203 mm cutting area, 5 hp spindle.",
    comment="ShopBot PRSalpha 96-48, production CNC router, 2667 x 1245 x 203 mm. One board.",
    axes={"x": {"max": "2667.0", "max_speed": "250.0", "max_acceleration": "2000.0"},
          "y": {"max": "1245.0", "max_speed": "250.0", "max_acceleration": "2000.0"},
          "z": {"min": "-203.0", "max_speed": "100.0", "max_acceleration": "1000.0"}},
    power_on_positions="[[0, 1333.0], [1, 622.0], [2, -101.0]]",
    replace=G.spec_edits(R, 18000.0, 3730.0, (1333.0, -3000.0, 1500.0)),
)


def build(definition: dict) -> dict:
    return G.build(definition, R)


CATALOGUE = {
    "name": "ShopBot PRSalpha 96-48", "subcategory": "routers",
    "blurb": "The ShopBot PRSalpha 96-48: a production CNC router with a 105 x 49 in cutting area and 8 in of Z travel.",
    "tags": ["router", "cnc", "shopbot", "prsalpha", "production"], "mass_g": 900000, "places": "f", "class": "standalone",
    "color": "#3a3c42", "accent": "#eb780f",
}
