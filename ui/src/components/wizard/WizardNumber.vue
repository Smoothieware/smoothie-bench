<template>
  <label class="wizard-field">
    <span>{{ label }}</span>
    <input class="p-inputtext p-component" type="number" :value="value" :min="min ?? undefined" :max="max ?? undefined"
      :step="step ?? 'any'" :disabled="disabled" @change="change">
    <input v-if="slider && min != null && max != null" class="wizard-slider" type="range" :aria-label="`${label} slider`"
      :value="Math.min(Math.max(value, min), max)" :min="min" :max="max" :step="step ?? 1" :disabled="disabled" @change="change">
  </label>
</template>

<script setup lang="ts">
defineProps<{ label: string; value: number; min?: number | null; max?: number | null; step?: number; disabled?: boolean; slider?: boolean }>();
const emit = defineEmits<{ input: [value: number] }>();

/** Accepts finite values provided by the native number input. */
function change(event: Event): void {
    const input = event.target;
    if (input instanceof HTMLInputElement && Number.isFinite(input.valueAsNumber)) emit('input', input.valueAsNumber);
}
</script>

<style scoped>
.wizard-field { display: grid; gap: .35rem; min-width: 0; }
.wizard-field input { width: 100%; min-width: 0; }
</style>
