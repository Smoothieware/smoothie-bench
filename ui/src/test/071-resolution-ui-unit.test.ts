// External
import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { Box3Helper, Mesh, MeshStandardMaterial, Raycaster, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import StockForm from '../components/StockForm.vue';
import { ESTIMATE_DEBOUNCE_MS, PITCH_PRESETS, default_form, validate_form } from '../format/stock_form';
import { column_key, neighbor_key, parse_column_key } from '../format/tile_columns';
import type { TileColumn } from '../format/tile_columns';
import { LEVEL_COLORS, WorkpieceView, level_of_column } from '../three/WorkpieceView';
import { ColumnProjection } from '../three/column_projection';
import { make_summary } from './fixtures';

/** SYNTHETIC 2 x 2 column at `pitch_mm`. */
function column(u: number, pitch_mm: number): TileColumn {
    return {
        u, v: 0, width: 2, height: 2, pitch_mm, origin_x_mm: u * 2 * pitch_mm, origin_y_mm: 0,
        top: new Float32Array(4).fill(5), bottom: new Float32Array(4).fill(0), version: 1,
    };
}

/** Colours of every mesh under the view, sorted. */
function colors(view: WorkpieceView): number[] {
    const found = new Set<number>();
    view.root.traverse(object => {
        if (object instanceof Mesh && object.material instanceof MeshStandardMaterial) {
            found.add(object.material.color.getHex());
        }
    });
    return [...found].sort((a, b) => a - b);
}

describe('mixed-level tile columns (plan 12 AR-22)', () => {
    it('should compose tall stock across signed footprints and restore coarse coverage on removal', () => {
        const make = (u: number, v: number, pitch_mm: number, high: number, low: number): TileColumn => ({
            u, v, pitch_mm, width: 32, height: 32, origin_x_mm: u * 32 * pitch_mm, origin_y_mm: v * 32 * pitch_mm,
            top: new Float32Array(1024).fill(high), bottom: new Float32Array(1024).fill(low), version: 1,
        });
        const coarse = make(0, 0, 0.1, 40, 10);
        const higher_fine = make(1, 1, 0.05, 44, 30);
        const lower_fine = make(0, 0, 0.05, 4, 0);
        const projection = new ColumnProjection();
        const result = projection.apply(new Map([['0/0', coarse], ['1/1@-1', higher_fine], ['0/0@-1', lower_fine]]), 0.1);
        expect(result.size).toBe(4);
        expect(result.get('0/0@-1')?.top[0]).toBe(40);
        expect(result.get('0/0@-1')?.top_levels?.[0]).toBe(0);
        expect(result.get('0/0@-1')?.bottom[0]).toBe(0);
        expect(result.get('1/1@-1')?.top[0]).toBe(44);
        expect(result.get('1/1@-1')?.top_levels?.[0]).toBe(-1);
        const restored = projection.apply(new Map([['1/1@-1', null], ['0/0@-1', null]]), 0.1);
        expect(restored.get('0/0')).toBe(coarse);
        expect(restored.get('0/0@-1')).toBeNull();
    });

    it('should keep columns of different levels apart and find neighbours at the same level', () => {
        expect(column_key({ axis: 'z', level: 0, u: 1, v: 2, w: 0 })).toBe('1/2');
        expect(column_key({ axis: 'z', level: 4, u: 1, v: 2, w: 3 })).toBe('1/2@4');
        expect(parse_column_key('1/2@4')).toEqual({ u: 1, v: 2, level: 4 });
        expect(parse_column_key('3/0')).toEqual({ u: 3, v: 0, level: 0 });
        expect(neighbor_key('1/2@4', -1, 0)).toBe('0/2@4');
        expect(neighbor_key('1/2', 0, -1)).toBe('1/1');
    });
});

describe('resolution map (plan 12 AR-21)', () => {
    it('should map a column pitch to its level, clamped to 0..6', () => {
        expect(level_of_column(0.1, 0.1)).toBe(0);
        expect(level_of_column(0.2, 0.1)).toBe(1);
        expect(level_of_column(1.6, 0.1)).toBe(4);
        expect(level_of_column(100, 0.1)).toBe(6);
        expect(level_of_column(0.05, 0.1)).toBe(0);
        expect(level_of_column(0.1, 0)).toBe(0);
    });

    it('should draw signed-level tiles and show the probe window only on the resolution map', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 0.1 }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map([['0/0@-4', column(0, 0.00625)]]) });
        view.set_precision_window({
            bounds_min_mm: [0, 0, 2], bounds_max_mm: [4, 5, 6], level: -4,
            pitch_mm: 0.00625, ray_capacity: 1024, tile_bytes: 64, replaced_tiles: ['z/0/0/0/0'],
            regions: [{ bounds_min_mm: [0, 0, 2], bounds_max_mm: [4, 5, 6], level: -4 }],
        });
        const ray = new Raycaster(new Vector3(0.002, 0.002, 10), new Vector3(0, 0, -1));
        expect(view.hover(ray)).toMatchObject({ level: -4, pitch_mm: 0.00625, is_precision: true });
        const outline = () => view.root.children.find(child => child instanceof Box3Helper);
        expect(outline()).toBeUndefined();
        view.set_level_map(true);
        expect(outline()?.visible).toBe(true);
        expect(colors(view)).toContain(0x41c8ed);
        view.set_precision_window(null);
        expect(outline()).toBeUndefined();
        view.dispose();
    });

    it('should tint tiles by level while the map is on and restore the stock colour after', () => {
        const view = new WorkpieceView();
        view.set_layout(make_summary({ full_pitch_mm: 0.1 }), [0, 0, 0]);
        view.apply({ is_cleared: false, columns: new Map([['0/0', column(0, 0.1)], ['1/0', column(1, 1.6)]]) });
        const stock = colors(view);
        expect(stock).toHaveLength(1);
        view.set_level_map(true);
        expect(colors(view)).toEqual([LEVEL_COLORS[0] as number, LEVEL_COLORS[4] as number].sort((a, b) => a - b));
        view.apply({ is_cleared: false, columns: new Map([['2/0', column(2, 0.4)]]) });
        expect(colors(view)).toContain(LEVEL_COLORS[2]);
        view.set_level_map(false);
        expect(colors(view)).toEqual(stock);
        view.dispose();
    });
});

describe('stock dialog resolution fields (plan 12 AR-23)', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    const dialog_props = { estimate: null, is_estimating: false, is_busy: false, problem: null };
    const global = { plugins: [PrimeVue] };

    it('should offer the four pitch presets and send the chosen mode', async () => {
        expect(PITCH_PRESETS.map(p => p.pitch_mm)).toEqual([0.5, 0.1, 0.05, 0.02]);
        const wrapper = mount(StockForm, { props: dialog_props, global });
        await wrapper.find('[data-testid="stock-pitch-fine"]').trigger('click');
        await wrapper.find('form').trigger('submit');
        expect(wrapper.emitted('submit')?.[0]?.[0]).toMatchObject({ pitch_mm: 0.05, resolution_mode: 'inherit' });
        wrapper.unmount();
        const form = { ...default_form(), resolution_mode: 'full' as const };
        expect(validate_form(form).create?.resolution_mode).toBe('full');
    });

    it('should disable Create when Full mode would not fit the budget', async () => {
        const estimate = {
            cells: 1, rays_total: 3, full_resolution_bytes: 9e9, optimized_estimate_bytes: 9e6,
            fits_budget_full: false, warnings: ['RES_FULL_TOO_BIG'], suggested_pitch_mm: 0.4,
        };
        const wrapper = mount(StockForm, { props: { ...dialog_props, estimate }, global });
        vi.advanceTimersByTime(ESTIMATE_DEBOUNCE_MS + 1);
        const submit = (): string | undefined => wrapper.find('[data-testid="stock-submit"]').attributes('disabled');
        expect(submit()).toBeUndefined();
        const mode = wrapper.findAllComponents({ name: 'Select' }).find(c => c.attributes('data-testid') === 'stock-mode');
        expect(mode).toBeDefined();
        mode?.vm.$emit('update:modelValue', 'full');
        await wrapper.vm.$nextTick();
        expect(submit()).toBeDefined();
        wrapper.unmount();
    });
});
