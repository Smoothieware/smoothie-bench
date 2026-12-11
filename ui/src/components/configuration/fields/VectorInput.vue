<template>
  <span class="vector-input" role="group" :aria-label="label">
    <UnitInput
      v-for="(name, index) in axis_names" :key="name" :model_value="model_value[index] ?? 0" :unit="unit"
      :label="`${label} ${name}`" :disabled="disabled" @commit="(value: number | null) => change(index, value)"
    />
  </span>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import UnitInput from './UnitInput.vue';

/** A point, direction or rotation. */
const props = defineProps<{
    model_value: readonly number[]; label: string; unit?: string; names?: readonly string[]; disabled?: boolean;
}>();
const emit = defineEmits<{ commit: [value: number[]] }>();

const axis_names = computed(() => props.names ?? ['x', 'y', 'z']);

/** Replaces one component. */
function change(index: number, value: number | null): void {
    emit('commit', axis_names.value.map((_, i) => i === index ? value ?? 0 : props.model_value[i] ?? 0));
}
</script>

<style scoped>
.vector-input { display: inline-flex; flex-wrap: wrap; gap: 0.5rem; }
</style>
