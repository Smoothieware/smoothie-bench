import { describe, expect, it } from 'vitest';
import type { Item } from '@shared-types/generated';
import { loose_start_warning, reached_machines } from '../workshop/hands_off';
import { samples_for } from '../workshop/sample_programs';
import { camera_image_path } from '../workshop/webcam';

const items = {
    cutter: { location: { on_machine: { machine: 'mill', mount: 'tool_mount' } } },
    stock: { location: { surface: {} } },
} as unknown as Record<string, Item>;

describe('hands off a turning spindle', () => {
    it('finds the machine for every route into or out of it', () => {
        for (const command of [{ take_off: { item_id: 'cutter' } }, { delete_item: { item_id: 'cutter' } }, { put_away: { item_id: 'cutter' } }, { set_hold: { item_id: 'cutter', hold: 'resting' as const } }]) {
            expect(reached_machines([command], items)).toEqual(['mill']);
        }
        expect(reached_machines([{ move_item: { item_id: 'stock', to: { on_machine: { machine: 'mill', mount: 'spool' } } } }], items)).toEqual(['mill']);
        expect(reached_machines([{ take_off: { item_id: 'stock' } }], items)).toEqual([]);
    });
    it('warns on a spindle start with a loose cutter only', () => {
        for (const line of ['M3 S50', 'm03', 'N10 M4']) expect(loose_start_warning(line, 'cutter')).toContain('WKS_TOOL_LOOSE');
        for (const line of ['M30', 'M5', 'G1 X3']) expect(loose_start_warning(line, 'cutter')).toBeNull();
        expect(loose_start_warning('M3', null)).toBeNull();
    });
    it('offers the milling samples on mills only and keeps the camera timeout within the server limit', () => {
        expect(samples_for('mill_desktop_3axis').map(sample => sample.name)).toContain('sample-drill-grid.gcode');
        expect(samples_for('laser_corexy_400').map(sample => sample.name)).not.toContain('sample-pocket-12mm.gcode');
        expect(samples_for('printer_delta_r120').map(sample => sample.name)).toContain('sample-print-line.gcode');
        expect(samples_for('mill_desktop_3axis').map(sample => sample.name)).not.toContain('sample-print-line.gcode');
        expect(samples_for('pick_place_scara').map(sample => sample.name)).toContain('sample-pick-and-place.gcode');
        for (const stamp of [0, 1999, 2000, 1_796_702_553_825]) expect(Number(camera_image_path('m', 'c', stamp).split('timeout_ms=')[1])).toBeLessThanOrEqual(10_000);
    });
});
