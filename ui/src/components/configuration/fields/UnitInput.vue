<template>
  <span class="unit-input">
    <InputText
      :id="id" :model-value="field.draft.value" inputmode="decimal" size="small" :disabled="disabled"
      :invalid="invalid || problem !== null" :aria-label="label" :aria-describedby="describedby"
      @update:model-value="(text: string | undefined) => field.set(text ?? '')" @blur="field.flush()" @keydown.enter="field.flush()"
    />
    <span v-if="displayed_unit.label" class="unit-input__unit">{{ displayed_unit.label }}</span>
    <small v-if="field.is_pending.value" class="unit-input__pending" role="status">saving</small>
    <small v-if="problem" class="unit-input__problem" role="alert">{{ problem }}</small>
  </span>
</template>

<script setup lang="ts">
// External
import InputText from 'primevue/inputtext';
import { computed, ref } from 'vue';

// Ours
import { use_field_commit } from '../../../composables/use_field_commit';
import { display_unit } from '../../../format/units';
import { use_view_preferences } from '../../../stores/ui_preferences';
import { read_number } from './number_text';

/** A number with its unit; only usable numbers are committed. */
const props = defineProps<{
    model_value: number | null; unit?: string; min?: number; max?: number; is_nullable?: boolean;
    id?: string; label?: string; describedby?: string; disabled?: boolean; invalid?: boolean;
}>();
const emit = defineEmits<{ commit: [value: number | null] }>();
const preferences = use_view_preferences();
const displayed_unit = computed(() => display_unit(props.unit ?? '', preferences.value));

/** Why the last typed text was not committed. */
const problem = ref<string | null>(null);
const field = use_field_commit<string>({
    kind: 'number',
    model: () => problem.value === null ? String(props.model_value === null ? '' : displayed_unit.value.display(props.model_value)) : rejected,
    on_commit: text => {
        const unit = displayed_unit.value;
        const read = read_number({
            text,
            min: props.min === undefined ? undefined : unit.display(props.min),
            max: props.max === undefined ? undefined : unit.display(props.max),
            is_nullable: props.is_nullable,
        });
        rejected = text;
        problem.value = read.is_ok ? null : read.error;
        if (!read.is_ok) return;
        const value = read.value === null ? null : unit.canonical(read.value);
        if (value !== props.model_value) emit('commit', value);
    },
});
/** The refused text, kept in the box so it can be corrected. */
let rejected = '';
</script>

<style scoped>
.unit-input { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 0.35rem; }
.unit-input :deep(input) { width: 8rem; }
.unit-input__unit { font-size: 0.8rem; color: var(--p-text-muted-color); }
.unit-input__pending { color: var(--p-text-muted-color); }
.unit-input__problem { color: var(--p-red-400); }
</style>
