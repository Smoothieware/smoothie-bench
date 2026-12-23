"""Synthetic fault injections. No board measurements."""
import unittest
from compare import differences


def event(kind, channel, value, time_us):
    return dict(action='halt', kind=kind, channel=channel, value=value, time_us=time_us)


class Controls(unittest.TestCase):
    def setUp(self):
        self.base = [
            event('pin', 'laser', 0, 100),
            event('pin', 'spindle', 0, 100),
            event('reply', 'console', 'ok', 130),
            event('stop', 'x', 1.5, 150),
            event('file', 'config', 'saved', 300),
            event('complete', 'board', True, 400),
        ]

    def compare(self, candidate):
        return list(differences(self.base, candidate))

    def test_self(self):
        self.assertEqual(self.compare(self.base), [])

    def test_reversed_outputs(self):
        diff = self.compare(self.base[1::-1] + self.base[2:])
        self.assertEqual(diff[0]['native_index'], 0)
        self.assertEqual({d['kind'] for d in diff}, {'insert', 'delete'})

    def test_missing_reply(self):
        diff, = self.compare(self.base[:2] + self.base[3:])
        self.assertEqual(diff['native'], [self.base[2]])

    def test_late_stop(self):
        candidate = self.base.copy()
        candidate[3] = dict(candidate[3], time_us=151)
        diff, = self.compare(candidate)
        self.assertEqual((diff['delay_us'], diff['native_index']), (1, 3))

    def test_file_after_ack(self):
        candidate = self.base.copy()
        candidate[4] = dict(candidate[4], value='changed')
        diff, = self.compare(candidate)
        self.assertEqual((diff['native_index'], diff['changed']), (4, ['value']))

    def test_duplicate(self):
        diff, = self.compare(self.base[:2] + self.base[1:])
        self.assertEqual(diff['kind'], 'insert')
