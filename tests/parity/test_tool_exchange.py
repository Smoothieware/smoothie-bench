"""Synthetic controls for incomplete exchanges and registered stock sections."""
from pathlib import Path
import unittest
from unittest.mock import patch

import tool_exchange as audit


class ExchangeControls(unittest.TestCase):
    def bad_sequence(self, labels):
        with patch.object(Path, 'read_text', return_value='emulation = "fast"'), \
             patch.object(audit, 'lines', return_value=[dict(label=k) for k in labels]):
            with self.assertRaisesRegex(ValueError, 'incomplete or reordered'):
                audit.capture(Path('fixture'), 'fast')

    def test_missing_pickup(self):
        self.bad_sequence([label for label in audit.STAGES if label != 'loaded2'])

    def test_reversed_return(self):
        self.bad_sequence(audit.STAGES[:-2] + audit.STAGES[-2:][::-1])

    def test_wrong_mode(self):
        with patch.object(Path, 'read_text', return_value='emulation = "exact"'):
            with self.assertRaisesRegex(ValueError, 'wrong board'):
                audit.capture(Path('fixture'), 'fast')

    def grid(self, offset):
        data = dict(piece_id='stock', axis='x', coordinate_mm=offset,
                    first_center_mm=[offset, 0, 0], step_u_mm=[0, 1, 0], step_v_mm=[0, 0, 1],
                    width=2, height=2, spacing_mm=1, bounds_min_mm=[0]*3,
                    bounds_max_mm=[2]*3, quality='settled')
        return data

    def test_shifted_plane(self):
        with patch.object(audit, 'read_grid', side_effect=[(self.grid(x), bytes(4)) for x in (0, 1)]):
            with self.assertRaisesRegex(ValueError, 'unmatched section'):
                audit.section([Path('a'), Path('b')], 3)

    def test_equal_totals_different_grooves(self):
        grids = [(self.grid(1), bytes(ids)) for ids in ([1, 0, 0, 1], [1, 0, 1, 0])]
        with patch.object(audit, 'read_grid', side_effect=grids):
            result = audit.section([Path('a'), Path('b')], 2)
            self.assertEqual(result['changed'], [[0, 1, 0, 1], [1, 1, 1, 0]])
