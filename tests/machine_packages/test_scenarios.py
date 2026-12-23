"""Synthetic coverage contract tests."""
import unittest
from pathlib import Path
from discovery import digest
from scenarios import cases, compare_results


class Scenarios(unittest.TestCase):
    def setUp(self):
        machine = dict(processes=[dict(process='milling', tool_mount='tool'),
                                  dict(process='extrusion', tool_mount='nozzle')],
                       peripherals=[dict(type='heater', peripheral_id='hotend')])
        self.entry = dict(id='hybrid', source='a', parsed=machine)
        self.snapshot = dict(templates=[self.entry], installed=dict(machines=[self.entry], placements=[]),
                             firmware='firmware')

    def test_hybrid_and_instance(self):
        rows = list(cases(self.snapshot, 'hybrid', 'both'))
        combinations = [row for row in rows if row['scenario'] == 'combined_processes']
        self.assertEqual(len(combinations), 4)
        self.assertEqual({r['group'] for r in combinations}, {'templates', 'installed'})
        self.assertEqual({r['mode'] for r in combinations}, {'exact', 'fast'})

    def test_unmapped(self):
        self.entry['parsed']['peripherals'][0]['type'] = 'unassigned'
        with self.assertRaisesRegex(ValueError, 'unassigned'):
            list(cases(self.snapshot, None, 'both'))

    def test_evidence(self):
        row = next(cases(self.snapshot, None, 'exact'))
        result = dict(row, expected=0, actual=0, verdict='pass', command=['verify'], reason='matched',
                      evidence_sha256=digest(Path(__file__)), path=__file__)
        self.assertEqual(compare_results([row], [result]), 1)
        for invalid in [[], [result, result], [dict(result, mode='fast')], [dict(result, verdict='open')],
                        [dict(result, actual=1)], [dict(result, inputs='stale')]]:
            with self.assertRaises(ValueError):
                compare_results([row], invalid)
