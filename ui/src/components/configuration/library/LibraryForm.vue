<template>
  <form class="library-form" @submit.prevent="emit('save')">
    <label v-for="field in fields" :key="field.key" class="library-form__row">
      <span>{{ field.label }}<small v-if="field.unit"> ({{ field.unit }})</small></span>
      <InputText v-if="field.input === 'text'" size="small" :model-value="String(model_value[field.key] ?? '')" :disabled="field.key === locked" :name="field.key" @update:model-value="(value: string | undefined) => set(field.key, value ?? '')" />
      <Checkbox v-else-if="field.input === 'flag'" binary :model-value="model_value[field.key] === true" @update:model-value="(value: boolean) => set(field.key, value)" />
      <input v-else-if="field.input === 'color'" type="color" :value="to_hex(model_value[field.key] as number[])" @input="(event: Event) => set(field.key, from_hex((event.target as HTMLInputElement).value))">
      <Select v-else-if="field.input === 'choice'" size="small" :model-value="model_value[field.key]" :options="choices(field)" option-label="label" option-value="value" @update:model-value="(value: string) => set(field.key, value)" />
      <span v-else-if="field.input === 'pair'" class="library-form__pair">
        <InputNumber v-for="index in [0, 1]" :key="index" size="small" :aria-label="`${field.label}, ${index === 0 ? 'low' : 'high'}`" :max-fraction-digits="4" :model-value="pair(field.key)?.[index] ?? null" @update:model-value="(value: number | null) => set_pair(field.key, index, value)" />
      </span>
      <span v-else-if="field.input === 'laser'" class="library-form__laser">
        <label v-for="member in LASER_MEMBERS" :key="member.key">{{ member.label }}
          <InputNumber size="small" :name="member.key" :max-fraction-digits="4" :model-value="laser_of(field.key)[member.key] ?? null" @update:model-value="(value: number | null) => set_laser(field.key, member.key, value)" />
        </label>
      </span>
      <InputNumber v-else size="small" :name="field.key" :max-fraction-digits="4" :model-value="number_of(field.key)" @update:model-value="(value: number | null) => set_number(field, value)" />
    </label>
    <Button type="submit" size="small" data-testid="save-entry">Save</Button>
    <Button type="button" size="small" text @click="emit('cancel')">Cancel</Button>
  </form>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Checkbox from 'primevue/checkbox';
import InputNumber from 'primevue/inputnumber';
import InputText from 'primevue/inputtext';
import Select from 'primevue/select';

// Ours
import { from_hex, LASER_MEMBERS, to_hex } from './library_forms';
import type { FormField } from './library_forms';

/** A table-driven form over a draft of one library entry. Nothing is stored until Save. */
const props = defineProps<{ fields: FormField[]; model_value: Record<string, unknown>; locked?: string }>();
const emit = defineEmits<{ change: [value: Record<string, unknown>]; save: []; cancel: [] }>();

/** Changes one member of the draft. */
function set(key: string, value: unknown): void {
    emit('change', { ...props.model_value, [key]: value });
}

/** The stored number of a field. */
function number_of(key: string): number | null {
    return props.model_value[key] as number | null;
}

/** Changes a number; a required one cannot be emptied. */
function set_number(field: FormField, value: number | null): void {
    if (value !== null || field.input === 'optional_number') set(field.key, value);
}

/** The two numbers of a range, if it is set. */
function pair(key: string): number[] | null {
    return Array.isArray(props.model_value[key]) ? props.model_value[key] as number[] : null;
}

/** Changes one end of a range; clearing an end clears the range. */
function set_pair(key: string, index: number, value: number | null): void {
    const next = [...(pair(key) ?? [value, value])];
    next[index] = value;
    set(key, value === null ? null : next);
}

/** The members of a laser response that are filled in. */
function laser_of(key: string): Record<string, number | null> {
    return (props.model_value[key] ?? {}) as Record<string, number | null>;
}

/** Changes one member; with every member empty there is no response of its own. */
function set_laser(key: string, member: string, value: number | null): void {
    const next = { ...Object.fromEntries(LASER_MEMBERS.map(each => [each.key, null])), ...laser_of(key), [member]: value };
    set(key, Object.values(next).every(each => each === null) ? null : next);
}

/** Select options of a choice. */
function choices(field: FormField): { value: string; label: string }[] {
    return Object.entries(field.options ?? {}).map(([value, option]) => ({ value, label: option.label }));
}
</script>

<style scoped>
.library-form { display: flex; flex-direction: column; gap: 0.5rem; max-width: 28rem; margin: 0.75rem 0; }
.library-form__row { display: grid; grid-template-columns: 14rem 1fr; align-items: center; gap: 0.5rem; }
.library-form__pair { display: flex; gap: 0.5rem; }
.library-form__laser { display: grid; gap: 0.25rem; }
</style>
