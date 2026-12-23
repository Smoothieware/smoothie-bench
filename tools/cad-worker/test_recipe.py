"""Analytical construction checks for the geometry document."""
import math
import unittest
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from recipe import evaluate, build


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return props.Mass()


class RecipeTests(unittest.TestCase):
    def test_expression(self):
        self.assertAlmostEqual(evaluate('max(2, width / 2) + sin_deg(30)', {'width': 10}), 5.5)

    def test_expression_errors(self):
        for text in ['x', '2**99999', '1/0', '1e888', 'open("x")', 'z[0]', 'True']:
            with self.subTest(text=text), self.assertRaises(ValueError):
                evaluate(text, {})

    def test_bored_plate(self):
        doc = dict(schema_version=1, parameters={'diameter': 4},
                   parts=[dict(id='plate', operation='box', size=[10, 20, 2]),
                          dict(id='bore', operation='cylinder', radius='diameter / 2', height=4),
                          dict(id='result', operation='difference', children=['plate', 'bore'])],
                   occurrences=[dict(id='fixed', part='result', link='frame')])
        item, = build(doc)
        self.assertAlmostEqual(volume(item['solid']), 400 - math.pi * 8)

    def test_collar_and_extrusion(self):
        doc = dict(schema_version=1, parts=[
            dict(id='collar', operation='rotate_extrude', profile=[[1,0],[2,0],[2,3],[1,3]]),
            dict(id='plate', operation='linear_extrude', height=3,
                 profile=[[0,0],[5,0],[5,5],[0,5]], holes=[[[1,1],[2,1],[2,2],[1,2]]])],
            occurrences=[dict(id='ring', link='frame', part='collar'),
                         dict(id='base', link='slide', part='plate', count=2, translation=['i*5',0,0])])
        ring, base, copy = build(doc)
        self.assertAlmostEqual(volume(ring['solid']), 9 * math.pi)
        self.assertAlmostEqual(volume(base['solid']), 72)
        self.assertEqual(copy['translation'], [5,0,0])

    def test_cycle_and_expansion_limit(self):
        for part,count in [(dict(operation='union', children=['a','a']), 1),
                           (dict(operation='box',size=[1,1,1]), 100000000)]:
            with self.assertRaises(ValueError):
                build(dict(schema_version=1, parts=[dict(id='a', **part)],
                           occurrences=[dict(id='x', part='a', link='base', count=count)]))

    def test_pivot_mirror_and_scale(self):
        parts = [dict(id='bracket', operation='box', size=[10, 4, 2], translation=[10,0,0]),
                 dict(id='opposite', operation='mirror', child='bracket', normal=[1,0,0]),
                 dict(id='rotated', operation='rotate', child='opposite', pivot=[-5,0,0],
                      axis=[0,0,1], angle=90),
                 dict(id='double', operation='scale', child='rotated', factor=2)]
        doc = dict(schema_version=1, parts=parts,
                   occurrences=[dict(id='finished', part='double', link='fixed')])
        item, = build(doc)
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(item['solid'], props)
        self.assertAlmostEqual(props.Mass(), 640)
        self.assertAlmostEqual(props.CentreOfMass().X(), -10)
        self.assertAlmostEqual(props.CentreOfMass().Y(), -10)

    def test_range_units_and_missing_fields(self):
        part = dict(id='box', operation='box', size=['extent', 2, 1])
        doc = dict(schema_version=1, parts=[part],
                   occurrences=[dict(id='first', part='box', link='fixed')])
        extent = dict(unit='mm', min=1, max=20, default=10)
        item, = build(dict(doc, parameters=dict(extent=extent)))
        self.assertAlmostEqual(volume(item['solid']), 20)
        for override in [dict(default=-1), dict(unit='deg'), dict(default=30)]:
            with self.assertRaises(ValueError):
                build(dict(doc, parameters=dict(extent=dict(extent, **override))))
