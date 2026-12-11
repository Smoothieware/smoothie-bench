<template>
  <Select
    :model-value="model_value" :options="list" option-label="label" option-value="value" size="small"
    :input-id="id" :disabled="disabled" :invalid="invalid" :aria-label="label" :aria-describedby="describedby"
    :placeholder="placeholder" :show-clear="is_nullable"
    @update:model-value="(value: string | null) => emit('commit', value)"
  >
    <template #option="{ option }"><span class="enum-select__option"><component :is="option.icon" v-if="option.icon" :size="16" /> {{ option.label }}</span></template>
  </Select>
</template>

<script setup lang="ts">
// External
import Select from 'primevue/select';
import { computed } from 'vue';

// Ours
import type { EnumOption } from './enum_option';

/** A choice among named values; commits at once. */
const props = defineProps<{
    model_value: string | null; options: Record<string, EnumOption>; id?: string; label?: string;
    describedby?: string; disabled?: boolean; invalid?: boolean; is_nullable?: boolean; placeholder?: string;
}>();
const emit = defineEmits<{ commit: [value: string | null] }>();

const list = computed(() => Object.entries(props.options).map(([value, option]) => ({ value, ...option })));
</script>

<style scoped>
.enum-select__option { display: inline-flex; align-items: center; gap: 0.4rem; }
</style>
