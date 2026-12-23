import { describe, expect, it } from 'vitest';
import type { MaterialView, ShopEntry } from '@shared-types/generated';
import { FALLBACK_MATERIAL, mount_for, workpiece_id_of, pen_load, printed_shape, requires_mounted_stock, workpiece_request } from '../workshop/machine_work';

const entry = { size_mm: [100, 80, 20], material: 'steel_mild', kind: 'stock' } as unknown as ShopEntry;
const materials = [{ id: 'steel_mild' }, { id: 'aluminum_6061' }] as unknown as MaterialView[];

describe('machine work', () => {
    it('should display the printer’s own plate without admitting detached stock or another plate', () => {
        expect(requires_mounted_stock('wk_build_item_4', 'item_4')).toBe(false);
        expect(requires_mounted_stock('wk_build_item_4', 'item_5')).toBe(true);
        expect(requires_mounted_stock('wk_item_6', 'item_4')).toBe(true);
        expect(requires_mounted_stock('sample', 'item_4')).toBe(false);
    });

    it('centres a rectangular blank on the tilting table even when the cutter parks off the platter', () => {
        const request = workpiece_request('i', 'x', entry, materials, [0, -300, -20], true);
        expect(request.body.origin_in_machine_mm).toEqual([-50, -40, 0]);
        expect(request.placement_note).toBeNull();
    });

    it('should centre stock under the resting tool, or set it beside a tool that rests lower than the stock is tall', () => {
        const origin = (rest_z: number) => workpiece_request('i', 'x', { ...entry, size_mm: [100, 100, 20] } as ShopEntry, materials, [150, -150, rest_z]).body.origin_in_machine_mm;
        expect(origin(40)).toEqual([100, -200, 0]);
        expect(origin(10)).toEqual([160, -200, 0]);
        const wide = workpiece_request('i', 'x', { ...entry, size_mm: [200, 200, 20] } as ShopEntry, materials, [150, -150, 10]);
        expect(wide.body.origin_in_machine_mm).toEqual([160, -250, 0]);
        expect(wide.placement_note).toContain('beyond the cutter');
    });

    it('builds a box workpiece of the catalogue size with a stable id', () => {
        const { body, material_note } = workpiece_request('item_7', 'Steel block', entry, materials);
        expect(body.id).toBe(workpiece_id_of('item_7'));
        expect(body.shape).toEqual({ kind: 'box', size_mm: [100, 80, 20] });
        expect(body.material).toBe('steel_mild');
        expect(body).not.toHaveProperty('pitch_mm');
        expect(material_note).toBeNull();
    });
    it('falls back to a known material and says so', () => {
        const { body, material_note } = workpiece_request('i', 'x', { ...entry, material: 'unobtainium' } as ShopEntry, materials);
        expect(body.material).toBe(FALLBACK_MATERIAL);
        expect(material_note).toContain('unobtainium');
    });
    it('mounts tools in the spindle, stock in the middle of the work area, and nothing else', () => {
        expect(mount_for('tool', [400, 300, 450])).toBe('tool_mount');
        expect(mount_for('stock', [400, 300, 450])).toEqual({ work_area: { x_mm: 200, y_mm: 150, yaw_deg: 0 } });
        expect(mount_for('stock', [501, 305, 450])).toEqual({ work_area: { x_mm: 250.5, y_mm: 152.5, yaw_deg: 0 } });
        expect(mount_for('furniture', [1, 1, 1])).toBeNull();
        expect(mount_for('consumable', [1, 1, 1], ['spool:1.75'])).toBe('spool');
        expect(mount_for('consumable', [1, 1, 1], ['material:pla'])).toBeNull();
        expect(mount_for('consumable', [1, 1, 1], ['holder:pen'])).toBe('tool_mount');
        expect(mount_for('accessory', [1, 1, 1], [], ['nozzle'])).toBe('tool_mount');
        expect(mount_for('accessory', [1, 1, 1], [], ['feeder'], 3)).toEqual({ feeder: { lane: 3 } });
    });
});

describe('printed shape', () => {
    it('should read a print from its item, and nothing from bought stock', () => {
        const params = { material: 'pla', print_x_mm: 99.9, print_y_mm: 99.8, print_z_mm: 0 };
        expect(printed_shape({ size_mm: [40, 1, 0.3], params })).toEqual({ size_mm: [40, 1, 0.3], material: 'pla', corner_mm: [99.9, 99.8, 0] });
        expect(printed_shape({ size_mm: null, params: {} })).toBeNull();
    });
});

describe('pen holder', () => {
    it('should draw with the clipped pen, and say when there is none', () => {
        expect(pen_load(null).tool_id).toBeNull();
        expect(pen_load({ name: 'Felt marker', entry: { sim_tool: 'marker_felt_2' } as ShopEntry }).tool_id).toBe('marker_felt_2');
    });
});

describe('stock forms', () => {
    it('sends round stock as an upright cylinder and the rest as a box', () => {
        const shape = (kind: string) => workpiece_request('i', 'x', { size_mm: [25, 25, 100], material: null, visual: { shape: kind } } as unknown as ShopEntry, [], null).body.shape;
        expect(shape('cylinder')).toEqual({ kind: 'cylinder', diameter_mm: 25, length_mm: 100, axis: 'z' });
        expect(shape('box')).toEqual({ kind: 'box', size_mm: [25, 25, 100] });
    });
});
