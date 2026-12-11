// External
import { defineStore } from 'pinia';
import { computed, shallowRef } from 'vue';

// Ours
import type { ExtruderView } from '@shared-types/generated';
import { use_machine_store } from './machine';

/** One extruder row of the consumables panel. */
export interface ExtruderRow {
    /** Extruder id. */
    id: string;
    /** Spool material. */
    material: string;
    /** Filament left, mm. */
    remaining_mm: number;
    /** Filament left, g. */
    remaining_g: number;
    /** Filament left as a share of a full spool, 0 to 100. */
    remaining_percent: number;
    /** The spool ran out. */
    is_runout: boolean;
    /** Less than 10% left (and not out yet), like `FDM_FILAMENT_LOW`. */
    is_low: boolean;
    /** Filament fed since the workpiece was created, mm. */
    used_mm: number;
    /** Deposited over commanded volume, percent (`null` before any extrusion). */
    deposit_ratio_percent: number | null;
    /** Beads deposited. */
    beads: number;
    /** Last layer height, mm (`null` before the first bead). */
    layer_height_mm: number | null;
    /** Hot-end temperature, °C. */
    hotend_c: number | null;
    /** Bed temperature, °C. */
    bed_c: number | null;
}

/** The panel row of one snapshot extruder. */
export function extruder_row(view: ExtruderView): ExtruderRow {
    const percent = view.filament_initial_mm > 0 ? (100 * view.filament_remaining_mm) / view.filament_initial_mm : 0;
    return {
        id: view.id,
        material: view.material,
        remaining_mm: view.filament_remaining_mm,
        remaining_g: view.filament_remaining_g,
        remaining_percent: Math.min(100, Math.max(0, percent)),
        is_runout: view.runout,
        is_low: !view.runout && percent < 10,
        used_mm: view.filament_used_mm,
        deposit_ratio_percent: view.commanded_mm3 > 0 ? (100 * view.deposited_mm3) / view.commanded_mm3 : null,
        beads: view.beads,
        layer_height_mm: view.layer_height_mm > 0 ? view.layer_height_mm : null,
        hotend_c: view.hotend_c,
        bed_c: view.bed_c,
    };
}

/**
 * FDM view state: the extruders of the latest snapshot (filament left, temperatures, layer height) and the
 * layer view height of the 3D view. The layer view is presentation state only (not persisted).
 */
export const use_extrusion_store = defineStore('extrusion', () => {
    const machine_store = use_machine_store();
    const layer_view_mm = shallowRef<number | null>(null);

    const extruders = computed<ExtruderRow[]>(() => (machine_store.readout_snapshot?.extruders ?? []).map(extruder_row));
    const has_extruders = computed(() => extruders.value.length > 0);
    const is_layer_view_on = computed(() => layer_view_mm.value !== null);

    /** Turns the layer view on at `height_mm` (part frame), or off with `null`. */
    function set_layer_view(height_mm: number | null): void {
        layer_view_mm.value = height_mm !== null && Number.isFinite(height_mm) ? height_mm : null;
    }

    return { layer_view_mm, extruders, has_extruders, is_layer_view_on, set_layer_view };
});
