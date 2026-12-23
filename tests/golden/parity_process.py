"""Run an existing process scenario under a verified mode. Set PARITY_CASE and PARITY_MODE."""
import importlib
import json
import os

from parity_mode import configure


def run(w):
    mode = configure(w)
    case = os.environ['PARITY_CASE']
    if case not in ('golden2', 'golden3', 'golden4', 'golden5', 'golden6', 'golden12'):
        raise ValueError(case)
    class ObservedWorkshop:
        def __getattr__(self, key):
            return getattr(w, key)

        def connect_control(self):
            w.connect_control()
            verify()

    observed = []

    def verify():
        boards = [b for b in w.get('/boards')['items']
                  if b.get('session_id') and b['status']['state'] == 'running']
        w.check(bool(boards) and all(b['status']['emulation'] == mode for b in boards),
                'live board modes', mode=mode, sessions=[b['session_id'] for b in boards])
        observed.extend(boards)

    importlib.import_module(case).run(ObservedWorkshop())
    verify()
    (w.folder / 'observed.json').write_text(json.dumps(dict(mode=mode, case=case, boards=observed,
                                                          pieces=w.pieces())))
