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
    <fieldset class="wizard-purpose__materials" :disabled="disabled">
      <legend>Materials you will work</legend>
      <label v-for="material in MATERIALS" :key="material.id">
        <input type="checkbox" :checked="request.design.purpose.materials.includes(material.id)"
          @change="emit('material', material.id, ($event.target as HTMLInputElement).checked)">
        {{ material.label }}
      </label>
    </fieldset>
    <label>
      <input type="checkbox" :checked="request.design.purpose.enclosed === true" :disabled="disabled"
        @change="emit('enclosed', ($event.target as HTMLInputElement).checked)">
      The machine will be enclosed
    </label>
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

/** Work material answers the advice rules understand. */
const MATERIALS = [
    { id: 'wood', label: 'Wood' }, { id: 'plastic', label: 'Plastic' }, { id: 'clear_acrylic', label: 'Clear acrylic' },
    { id: 'aluminium', label: 'Aluminium' }, { id: 'steel', label: 'Steel' },
];

defineProps<{ request: DesignRequest; disabled: boolean }>();
const emit = defineEmits<{ size: [axis: 0 | 1 | 2, value: number]; name: [name: string]; mass: [value: number]; tolerance: [tolerance: number];
    material: [id: string, is_chosen: boolean]; enclosed: [is_enclosed: boolean] }>();
</script>

<style scoped>
.wizard-purpose, .wizard-purpose__name { display: grid; gap: .55rem; }
.wizard-purpose { gap: .85rem; }
.wizard-purpose__dimensions { display: grid; grid-template-columns: repeat(auto-fit, minmax(7rem, 1fr)); gap: .65rem; }
.wizard-purpose__materials { display: flex; flex-wrap: wrap; gap: .75rem; }
.wizard-purpose__process { margin: 0; color: var(--p-text-muted-color); font-size: .9rem; }
</style>
