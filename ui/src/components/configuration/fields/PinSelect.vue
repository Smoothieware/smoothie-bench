<template>
  <span class="pin-select">
    <Select
      v-if="boards.length > 1" :model-value="board_id" :options="[...boards]" size="small" :disabled="disabled"
      :aria-label="`${label} board`" @update:model-value="(board: string) => emit('board', board)"
    />
    <Select
      :model-value="model_value" :options="options" option-label="name" option-value="name" editable show-clear size="small"
      :virtual-scroller-options="options.length > 100 ? { itemSize: 34 } : undefined" :input-id="id" :disabled="disabled" :invalid="invalid" :aria-label="label" :aria-describedby="describedby"
      placeholder="none" @update:model-value="(pin: string | null) => field.set(pin ?? '')" @blur="field.flush()"
    >
      <template #option="{ option }">
        <span class="pin-select__option">{{ option.name }} <small>{{ option.detail }}<template v-if="option.uses.length > 0">, used</template></small></span>
      </template>
    </Select>
    <small v-if="field.is_pending.value" role="status">saving</small>
    <small v-if="uses.length > 0" class="pin-select__uses"><IconAlertTriangle :size="14" /> On the board's config, also used by: {{ uses.map(use => `[${use.section}] ${use.key}`).join(', ') }}</small>
  </span>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle } from '@tabler/icons-vue';
import Select from 'primevue/select';
import { computed, watch } from 'vue';

// Ours
import { use_field_commit } from '../../../composables/use_field_commit';
import { use_builder_library_store } from '../../../stores/builder_library';
import { pin_options, pin_uses_of } from './pin_options';
import type { PinNeed } from './pin_options';

/** A board pin, picked from the catalogue or typed in SmoothieV2 syntax (the server validates it). */
const props = withDefaults(defineProps<{
    model_value: string | null; board_id: string; boards?: readonly string[]; need?: PinNeed;
    id?: string; label?: string; describedby?: string; disabled?: boolean; invalid?: boolean;
}>(), { boards: () => [], need: 'any', id: undefined, label: 'Pin', describedby: undefined });
const emit = defineEmits<{ commit: [pin: string | null]; board: [board_id: string] }>();

const library = use_builder_library_store();
const options = computed(() => pin_options(library.catalogs[props.board_id], props.need, library.declarations[props.board_id]?.pins));
const uses = computed(() => pin_uses_of(library.catalogs[props.board_id], field.draft.value));
const field = use_field_commit<string>({
    kind: 'text',
    model: () => props.model_value ?? '',
    on_commit: text => {
        const pin = text.trim() === '' ? null : text.trim();
        if (pin !== props.model_value) emit('commit', pin);
    },
});

// Side effect only: fetch the pins of the board shown.
watch(() => props.board_id, board => void library.load_pins(board), { immediate: true });
watch(() => props.board_id, board => { if (board) void library.load_declarations(board); }, { immediate: true });
</script>

<style scoped>
.pin-select { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 0.4rem; }
.pin-select__option small { color: var(--p-text-muted-color); margin-left: 0.5rem; }
.pin-select__uses { display: inline-flex; align-items: center; gap: 0.25rem; color: var(--p-text-muted-color); }
</style>
