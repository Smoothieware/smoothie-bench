"""Known geometry in millimetres. No manufacturer files required."""
import math
import unittest

from OCP.BRepBndLib import BRepBndLib
from OCP.BRepGProp import BRepGProp
from OCP.Bnd import Bnd_Box
from OCP.GProp import GProp_GProps
from geometry import construct


class GeometryTests(unittest.TestCase):
    def test_xyz_rotation_and_translation(self):
        solid = construct({'box': {'size': [2, 4, 6]}},
                          {'rotation_euler_deg': [90, 90, 0], 'translation': [4, 5, 6]})
        box = Bnd_Box()
        BRepBndLib.AddOptimal_s(solid, box)
        bounds = (*box.CornerMin().Coord(), *box.CornerMax().Coord())
        for actual, expected in zip(bounds, (1, 4, 4, 7, 6, 8), strict=True):
            self.assertAlmostEqual(actual, expected, places=5)

    def test_primitive_volumes(self):
        for shape, expected in [
            ({'sphere': {'radius': 3}}, 36 * math.pi),
            ({'capsule': {'radius': 3, 'height': 2}}, 54 * math.pi),
            ({'cylinder': {'radius': 2, 'height': 3}}, 12 * math.pi),
            ({'triangle_prism': {'side': 4, 'height': 3}}, 12 * math.sqrt(3)),
        ]:
            with self.subTest(shape=shape):
                props = GProp_GProps()
                BRepGProp.VolumeProperties_s(construct(shape, {}), props)
                self.assertAlmostEqual(props.Mass(), expected, places=5)

    def test_negative_radius_is_invalid(self):
        with self.assertRaises(ValueError):
            construct({'sphere': {'radius': -2}}, {})
