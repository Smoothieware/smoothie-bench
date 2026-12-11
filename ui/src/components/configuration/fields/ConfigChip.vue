<template>
  <router-link
    :to="{ path: '/configuration/board-config', query: target }" class="config-chip" :class="`config-chip--${state}`"
    :title="explanation" :data-state="state"
  >
    <IconCheck v-if="state === 'match'" :size="14" />
    <IconAlertTriangle v-else-if="state === 'mismatch'" :size="14" />
    <IconInfoCircle v-else :size="14" />
    <span>{{ board_id }} config.ini: [{{ section }}] {{ setting }}<template v-if="found"> = {{ found.value }}</template><template v-else> not set</template></span>
  </router-link>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconCheck, IconInfoCircle } from '@tabler/icons-vue';
import { computed, watch } from 'vue';

// Ours
import { use_builder_library_store } from '../../../stores/builder_library';
import { is_same_value, setting_id } from '../../../stores/config_text';

/** How a setting of the machine compares with the board's `config.ini` (the file on disk). */
const props = defineProps<{ board_id: string; section: string; setting: string; expected: string | number | boolean | null }>();

const library = use_builder_library_store();
const found = computed(() => library.configs[props.board_id]?.get(setting_id(props.section, props.setting)));
const state = computed<'match' | 'mismatch' | 'absent'>(() => {
    if (found.value === undefined) return 'absent';
    return props.expected === null || is_same_value(found.value.value, props.expected) ? 'match' : 'mismatch';
});
const explanation = computed(() => {
    if (state.value === 'absent') return 'The file does not set this key.';
    const origin = `config.ini line ${found.value?.line}`;
    const text = state.value === 'match' ? `Matches ${origin}.` : `The machine says ${props.expected}; ${origin} says ${found.value?.value}.`;
    return is_overridable.value ? `${text} config-override is on: values saved with M500 take precedence over this file.` : text;
});
const is_overridable = computed(() => library.configs[props.board_id]?.get(setting_id('general', 'config-override'))?.value === 'true');
const target = computed(() => ({ board: props.board_id, ...(found.value ? { line: String(found.value.line) } : {}) }));

// Side effect only: read the file of the board shown.
watch(() => props.board_id, board => void library.load_config(board), { immediate: true });
</script>

<style scoped>
.config-chip { display: inline-flex; align-items: center; gap: 0.3rem; padding: 0.1rem 0.45rem; border-radius: 999px; border: 1px solid var(--p-content-border-color); font-size: 0.75rem; color: var(--p-text-muted-color); text-decoration: none; }
.config-chip--match { color: var(--p-green-400); }
.config-chip--mismatch { color: var(--p-orange-400); }
</style>
