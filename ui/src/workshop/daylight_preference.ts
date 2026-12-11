// External
import { ref, watch } from 'vue';
// Ours
import type { DaylightMode } from '../three/workshop/daylight';

const KEY = 'workshop.daylight';
const MODES: readonly DaylightMode[] = ['clock', 'day', 'night'];

/** How the room is lit (a per-browser comfort choice); the default follows the clock. */
export const daylight_mode = ref<DaylightMode>(((): DaylightMode => {
    const stored = globalThis.localStorage?.getItem(KEY) as DaylightMode | null;
    return stored !== null && MODES.includes(stored) ? stored : 'clock';
})());
watch(daylight_mode, value => { globalThis.localStorage?.setItem(KEY, value); }, { flush: 'sync' });
