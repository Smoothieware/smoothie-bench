"""Run via the golden runner with PARITY_MODE=exact or fast, one isolated workshop per run."""
import json
import os
import time
from parity_mode import configure

from golden114 import board
from golden115 import POCKET, enter_view, section


def run(w):
    mode = configure(w)
    page = w.page
    page.wait_for_selector('[data-testid=workshop-canvas]')
    page.wait_for_timeout(5000)
    mill_id = next(e['id'] for e in w.catalogue if e['id'].startswith('mill_desktop_3axis'))
    wanted = [mill_id, 'vise_machine_100_mm', 'stock_aluminum_6061_block_100_x_100_x_20', 'endmill_3mm']
    w.order(wanted)
    w.open_parcels()
    mill, vise, stock, tool = (w.item(i) for i in wanted)
    for part in (vise, stock, tool):
        w.put_on(part, mill)
    w.hold(mill, stock, 'vised')
    w.select(mill)
    page.click('[data-testid=item-power]')
    piece = w.wait('workpiece', w.pieces)[0]
    w.connect_control()
    w.home()
    w.check(board(w)['status']['emulation'] == mode, 'verified board mode', mode=mode)
    x, y = piece['origin_in_machine_mm'][:2]
    for line in ('G90', 'G0 Z-30 F900', f'G0 X{x:.2f} Y{-y-50:.2f} F3000', 'M400'):
        w.send(line)
    w.settle()
    w.send('G10 L20 P1 X0 Y0')
    w.send('G0 Z-40 F600')
    w.settle()
    w.send('G10 L20 P1 Z0')
    w.settle()
    base = f'/sessions/{w.session()}/workpieces/{piece["id"]}'
    w.put(base + '/resolution', {'mode': 'full'})
    w.run_program('pocket.gcode', POCKET.format(dwell=6), 1)
    w.close_computer()
    enter_view(w, mill)
    frames = []
    start = time.monotonic()
    if os.environ.get('PARITY_RECORD', '1') == '0':
        page.wait_for_timeout(35_000)
    while time.monotonic() - start < 35:
        elapsed = time.monotonic() - start
        path = w.folder / f'cut-{len(frames):04}.jpg'
        page.screenshot(path=str(path), quality=86)
        frames.append([elapsed, w.pieces()[0]['removed_mm3'], path.name])
        page.wait_for_timeout(200)
    (w.folder / 'frames.json').write_text(json.dumps(frames))
    w.steady('finished pocket', lambda: w.pieces()[0]['removed_mm3'])
    final = w.pieces()[0]
    w.check(95 < final['removed_mm3'] < 135, 'pocket volume', removed=final['removed_mm3'])
    w.check(board(w)['status']['emulation'] == mode, 'mode unchanged')
    for resolution in ('full', 'optimized'):
        w.put(base + '/resolution', {'mode': resolution})
        # Centre planes plus the grazing corner seen in the original Z comparison.
        for axis, offset in [('z', 1), ('z', 3), ('x', 15), ('x', 19.5), ('y', 50), ('y', 52.6)]:
            i = 'xyz'.index(axis)
            local = (final['bounds_max_mm'][i] - offset if axis == 'z'
                     else final['bounds_min_mm'][i] + offset)
            at = final['origin_in_machine_mm'][i] + local
            data, cells = section(w, base, axis, at, quality='settled')
            w.check(data['exact'] and abs(data['coordinate_mm'] - at) < 0.0001
                    and abs(data['first_center_mm'][i] - at) < 0.0001,
                    'settled section at requested coordinate', axis=axis, requested=at,
                    actual=data['coordinate_mm'])
            if (axis, offset) in [('x', 15), ('y', 50)]:
                w.check(cells.count(1) < (data['width'] - 1) * (data['height'] - 1),
                        'centre section intersects pocket', axis=axis)
            (w.folder / f'{resolution}-{axis}-{offset}.json').write_text(json.dumps(data))
    (w.folder / 'piece.json').write_text(json.dumps(final))
