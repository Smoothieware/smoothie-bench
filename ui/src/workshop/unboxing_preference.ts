// External
import { ref, watch } from 'vue';

/** Where this browser keeps the choice. */
const KEY = 'workshop.skip_unboxing';

/** Whether deliveries open by themselves (plan 22, quick add and skip unboxing). A per-browser comfort choice. */
export const skip_unboxing = ref(globalThis.localStorage?.getItem(KEY) === 'true');
watch(skip_unboxing, value => { globalThis.localStorage?.setItem(KEY, String(value)); }, { flush: 'sync' });
