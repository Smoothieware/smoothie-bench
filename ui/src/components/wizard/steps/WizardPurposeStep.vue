<template>
  <div class="wizard-purpose">
    <ExamplePicker :disabled="disabled" />
    <label class="wizard-purpose__name">
      <span>Machine name</span>
      <InputText :model-value="request.name" maxlength="80" :disabled="disabled" @update:model-value="emit('name', $event ?? '')" />
    </label>
    <div class="wizard-purpose__dimensions">
      <WizardNumber v-for="axis in [0, 1, 2] as const" :key="axis" :label="`Part ${['width', 'depth', 'height'][axis]} (mm)`"
        :value="request.design.purpose.part_size_mm[axis]" :min="0.001" :disabled="disabled" @input="emit('size', axis, $event)" />
    </div>
    <WizardNumber label="Intended part mass (kg)" :value="request.design.purpose.part_mass_kg" :min="0"
      :disabled="disabled" @input="emit('mass', $event)" />
    <WizardNumber label="Target tolerance (mm)" :value="request.design.purpose.tolerance_mm" :min="0.000001"
      :disabled="disabled" @input="emit('tolerance', $event)" />
    <p class="wizard-purpose__process">Process: {{ request.design.purpose.processes.join(', ') }}</p>
  </div>
</template>

<script setup lang="ts">
// External
import InputText from 'primevue/inputtext';

// Ours
import type { DesignRequest } from '@shared-types/generated';
import WizardNumber from '../WizardNumber.vue';
import ExamplePicker from './ExamplePicker.vue';

defineProps<{ request: DesignRequest; disabled: boolean }>();
const emit = defineEmits<{ size: [axis: 0 | 1 | 2, value: number]; name: [name: string]; mass: [value: number]; tolerance: [tolerance: number] }>();
</script>

<style scoped>
.wizard-purpose, .wizard-purpose__name { display: grid; gap: .55rem; }
.wizard-purpose { gap: .85rem; }
.wizard-purpose__dimensions { display: grid; grid-template-columns: repeat(auto-fit, minmax(7rem, 1fr)); gap: .65rem; }
.wizard-purpose__process { margin: 0; color: var(--p-text-muted-color); font-size: .9rem; }
</style>
