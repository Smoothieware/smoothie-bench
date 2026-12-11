// External
import { onBeforeUnmount, shallowRef, watch } from 'vue';
import type { Ref, ShallowRef } from 'vue';

// Ours
import type { ServiceResult } from '../services/result';

/** Shortest time between two reads of a layer, ms. */
export const LAYER_PERIOD_MS = 1000;

/** What a layer is read from; `null` while it is not shown. */
export interface LayerSource {
    session_id: string;
    workpiece_id: string;
    version: number;
}

/** Follows one layer of the shown workpiece: one read per changed version, at most one per period. */
export function use_workpiece_layer<T>(
    source: Ref<LayerSource | null>, load: (wanted: LayerSource) => Promise<ServiceResult<T>>,
): { value: ShallowRef<T | null> } {
    const layer: ShallowRef<T | null> = shallowRef(null);
    let timer: ReturnType<typeof setTimeout> | null = null;
    let is_loading = false;
    let read_key = '';
    let is_stopped = false;

    const key_of = (value: LayerSource): string => JSON.stringify([value.session_id, value.workpiece_id, value.version]);

    function schedule(delay_ms: number): void {
        if (timer !== null || is_loading || is_stopped) return;
        timer = setTimeout(() => {
            timer = null;
            void read();
        }, delay_ms);
    }

    async function read(): Promise<void> {
        const wanted = source.value;
        if (wanted === null || key_of(wanted) === read_key) return;
        is_loading = true;
        const result = await load(wanted);
        is_loading = false;
        const now = source.value;
        if (now === null || is_stopped) return;
        if (result.is_ok && now.session_id === wanted.session_id && now.workpiece_id === wanted.workpiece_id) {
            layer.value = result.value;
            read_key = key_of(wanted);
        }
        if (key_of(now) !== read_key) schedule(LAYER_PERIOD_MS);
    }

    watch(source, (value, previous) => {
        if (value?.session_id !== previous?.session_id || value?.workpiece_id !== previous?.workpiece_id) {
            layer.value = null;
            read_key = '';
        }
        if (value !== null) schedule(0);
    }, { immediate: true });

    onBeforeUnmount(() => {
        is_stopped = true;
        if (timer !== null) clearTimeout(timer);
    });

    return { value: layer };
}
