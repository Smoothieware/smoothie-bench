import { computed, onBeforeUnmount } from 'vue';
import type { Ref } from 'vue';

import { use_workshop_store } from '../stores/workshop';

/** How often an open wireless pendant loses charge, and how much: a full battery lasts 50 minutes of use. Synthetic. */
export const DRAIN_MS = 30_000;
export const DRAIN_STEP = 0.01;

/** The battery of a wireless device while its window is open; null for a wired one. */
export function use_battery(item_id: Ref<string>) {
    const store = use_workshop_store();
    const battery = computed(() => store.workshop?.items[item_id.value]?.state.battery ?? null);
    const is_dead = computed(() => battery.value !== null && battery.value <= 0);
    function set_battery(level: number): void {
        void store.send([{ set_battery: { item_id: item_id.value, level: Math.max(0, Math.min(1, level)) } }]);
    }
    const timer = setInterval(() => {
        if (battery.value !== null && battery.value > 0) set_battery(battery.value - DRAIN_STEP);
    }, DRAIN_MS);
    onBeforeUnmount(() => clearInterval(timer));
    return { battery, is_dead, set_battery };
}
