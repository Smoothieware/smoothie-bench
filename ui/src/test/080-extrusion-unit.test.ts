// External
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { Vector3, MeshStandardMaterial } from 'three';
import { beforeEach, describe, expect, it } from 'vitest';

// Ours
import type { TileColumn } from '../format/tile_columns';
import { PLAIN_DRAW, TileMesh } from '../three/heightfield_mesh';
import { cut_cells, make_palette } from '../three/tile_surface';
import type { SurfaceSampler } from '../three/tile_seams';
import ExtrusionPanel from '../components/ExtrusionPanel.vue';
import { extruder_row, use_extrusion_store, type ExtruderRow } from '../stores/extrusion';
import { use_machine_store } from '../stores/machine';
import { WorkpieceView, material_color } from '../three/WorkpieceView';
import { make_extruder, make_snapshot } from './fixtures';

describe('extruder rows', () => {
    it('should compute the filament share, the deposit ratio and hide an unknown layer height', () => {
        const row = extruder_row(make_extruder());
        expect(row.remaining_percent).toBeCloseTo(90.909, 2);
        expect(row.deposit_ratio_percent).toBeCloseTo(98.46, 1);
        expect(row.is_low).toBe(false);
        expect(row.layer_height_mm).toBe(0.2);
        const fresh = extruder_row(make_extruder({ commanded_mm3: 0, deposited_mm3: 0, layer_height_mm: 0 }));
        expect(fresh.deposit_ratio_percent).toBeNull();
        expect(fresh.layer_height_mm).toBeNull();
    });

    it('should flag a low spool and a run-out spool separately and clamp the share', () => {
        expect(extruder_row(make_extruder({ filament_remaining_mm: 1000 })).is_low).toBe(true);
        const out = extruder_row(make_extruder({ filament_remaining_mm: 0, runout: true }));
        expect([out.is_runout, out.is_low, out.remaining_percent]).toEqual([true, false, 0]);
        expect(extruder_row(make_extruder({ filament_initial_mm: 0 })).remaining_percent).toBe(0);
    });
});

describe('extrusion store', () => {
    beforeEach(() => {
        setActivePinia(createPinia());
    });

    it('should list the extruders of the latest snapshot and hold the layer view height', () => {
        const machine = use_machine_store();
        const store = use_extrusion_store();
        expect(store.has_extruders).toBe(false);
        machine.apply_snapshot(make_snapshot({ extruders: [make_extruder()] }), 0);
        expect(store.extruders.map(row => row.id)).toEqual(['hotend']);
        store.set_layer_view(1.4);
        expect([store.layer_view_mm, store.is_layer_view_on]).toEqual([1.4, true]);
        store.set_layer_view(Number.NaN);
        expect(store.layer_view_mm).toBeNull();
    });
});

describe('extrusion panel', () => {
    /** Panel inputs (the component's props). */
    interface PanelProps {
        extruders: ExtruderRow[];
        layer_view_mm: number | null;
        z_range_mm: [number, number] | null;
        can_command: boolean;
    }

    /** Mounts the panel. */
    function panel(props: Partial<PanelProps> = {}): ReturnType<typeof mount> {
        const all: PanelProps = { extruders: [extruder_row(make_extruder())], layer_view_mm: null, z_range_mm: [0, 4], can_command: true, ...props };
        return mount(ExtrusionPanel, { props: all, global: { plugins: [PrimeVue] } });
    }

    it('should show the filament left, temperatures and layer height', () => {
        const wrapper = panel();
        expect(wrapper.get('[data-testid="extruder-remaining"]').text()).toContain('300.00 m left, 909 g');
        expect(wrapper.get('[data-testid="extruder-layer"]').text()).toContain('0.20 mm');
        expect(wrapper.text()).toContain('205.0 °C');
        expect(wrapper.find('[data-testid="extruder-runout"]').exists()).toBe(false);
        expect(wrapper.get('[role="meter"]').attributes('aria-valuenow')).toBe('91');
    });

    it('should ask for a new spool on the extruder, and not while a command cannot be sent', async () => {
        const wrapper = panel();
        await wrapper.get('[data-testid="spool-replace-hotend"]').trigger('click');
        expect(wrapper.emitted('replace_spool')).toEqual([['hotend']]);
        const busy = panel({ can_command: false });
        expect(busy.get('[data-testid="spool-replace-hotend"]').attributes('disabled')).toBeDefined();
    });

    it('should mark a run-out spool', () => {
        const wrapper = panel({ extruders: [extruder_row(make_extruder({ filament_remaining_mm: 0, runout: true }))] });
        expect(wrapper.get('[data-testid="extruder-runout"]').text()).toContain('Run out');
    });

    it('should step the layer view by one layer within the workpiece', async () => {
        const wrapper = panel({ layer_view_mm: 3.9 });
        await wrapper.get('[data-testid="layer-up"]').trigger('click');
        await wrapper.get('[data-testid="layer-down"]').trigger('click');
        const events = wrapper.emitted('set_layer_view') ?? [];
        expect(events[0]?.[0]).toBe(4);
        expect(events[1]?.[0]).toBeCloseTo(3.7, 9);
        const range = wrapper.get('[data-testid="layer-view-range"]');
        (range.element as HTMLInputElement).value = '2';
        await range.trigger('input');
        expect(wrapper.emitted('set_layer_view')?.[2]?.[0]).toBe(2);
    });

    it('should hide the layer view without a workpiece', () => {
        expect(panel({ z_range_mm: null }).find('[data-testid="layer-view-toggle"]').exists()).toBe(false);
    });
});

describe('workpiece layer view and colours', () => {
    it('should clip above the layer height in the workpiece frame and follow the workpiece', () => {
        const view = new WorkpieceView();
        view.root.position.set(10, 20, 30);
        view.set_clip_height(2);
        expect(view.clip_height).toBe(2);
        const plane = view.clip_plane_world;
        // Kept (non-negative distance) below the part-frame height 2, i.e. machine Z 32.
        expect(plane?.distanceToPoint(new Vector3(0, 0, 31.5))).toBeGreaterThan(0);
        expect(plane?.distanceToPoint(new Vector3(0, 0, 32.5))).toBeLessThan(0);
        view.root.position.set(10, 20, 40);
        view.frame(0, () => null);
        expect(plane?.distanceToPoint(new Vector3(0, 0, 41.5))).toBeGreaterThan(0);
        view.set_clip_height(null);
        expect([view.clip_height, view.clip_plane_world]).toEqual([null, null]);
        view.dispose();
    });

    it('should colour printing and US-spelled materials', () => {
        expect(material_color(['aluminum_6061'])).toBe(0xb8c0c8);
        expect(material_color(['petg'])).toBe(0x9fd3d8);
        expect(material_color(['pla'])).toBe(0xe8e4d8);
    });
});

describe('workpiece material colours and layer cut', () => {
    /** A 2 x 2 column: material 1 on the left, 5 on the right, top 4 mm. */
    function column(bottom: number[] = [0, 0, 0, 0]): TileColumn {
        return {
            u: 0, v: 0, width: 2, height: 2, pitch_mm: 1, origin_x_mm: 0, origin_y_mm: 0, version: 1,
            top: Float32Array.from([4, 4, 4, 4]), bottom: Float32Array.from(bottom), material: Uint8Array.from([1, 5, 1, 5]),
        };
    }
    const sampler: SurfaceSampler = { height_at: () => 4, level_at: () => undefined, lattice_origin: () => [0, 0] };
    const palette = make_palette([{ material_index: 1, color_srgb: [255, 0, 0] }, { material_index: 5, color_srgb: [0, 0, 255] }], 0x00ff00);

    it('should colour each vertex by the material of its sample', () => {
        const tile = new TileMesh(new MeshStandardMaterial());
        tile.update(column(), sampler, 0, { ...PLAIN_DRAW, palette });
        const colors = tile.top.getAttribute('color').array;
        expect([...colors.slice(0, 6)]).toEqual([1, 0, 0, 0, 0, 1]);
        tile.dispose();
    });

    it('should fill the cut at the layer height only where material spans it', () => {
        const tile = new TileMesh(new MeshStandardMaterial());
        tile.update(column(), sampler, 0, { ...PLAIN_DRAW, palette });
        tile.set_cap(2);
        expect(tile.cap.drawRange.count).toBe(4 * 6);
        expect(tile.cap.getAttribute('position').array[2]).toBeCloseTo(1.999, 5);
        for (const height of [4.5, null]) {
            tile.set_cap(height);
            expect(tile.cap.drawRange.count).toBe(0);
        }
        tile.update(column([3, 3, 3, 3]), sampler, 0, { ...PLAIN_DRAW, palette });
        expect(cut_cells(column([3, 3, 3, 3]), new Float32Array(9).fill(4), 1, 2)).toEqual([]);
        tile.dispose();
    });
});
