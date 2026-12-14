<template>
  <div class="travel">
    <WizardNumber v-for="axis in axes" :key="axis.id" :label="travel_label(axis.id)"
      :value="axis.value" :min="10" :max="15000" slider :disabled="disabled" @input="emit('travel', axis.id, $event)" />
    <template v-if="mode === 'linear_delta'">
      <WizardNumber label="Shared carriage stroke (mm)" :value="tower_stroke" :min="10" :max="20000"
        :disabled="disabled" @input="emit('parameter', 'tower_travel_mm', $event)" />
      <p>All three carriages use the same calibration and home against their upper switches. The reachable width shrinks near the top.</p>
    </template>
    <template v-else-if="mode === 'rotary_delta'">
      <WizardNumber v-for="parameter in rotary_calibration" :key="parameter.key" :label="parameter.label"
        :value="parameter.value" :min="parameter.min" :max="parameter.max"
        :disabled="disabled" @input="emit('parameter', parameter.key, $event)" />
      <p>All three arms share one angular calibration. Homing raises the tool until each arm reaches its switch angle.</p>
    </template>
    <p v-else>Unchanged axes use catalogue defaults. The preview joints move within the configured travel.</p>
    <WizardAxisComparison v-if="mode !== 'rotary_delta'" :entries="entries" :proposal="proposal" :disabled="disabled"
      :coupled="mode === 'linear_delta'" @compare="emit('compare', $event)" @apply="emit('apply', $event)" />
    <WizardAxisPickers :axes="axis_designs" :entries="entries" :disabled="disabled"
      @part="(group, part, id) => emit('part', group, part, id)" @endstop="(group, end, value) => emit('endstop', group, end, value)" />
    <WizardEstimates :estimates="estimates" />
  </div>
</template>

<script setup lang="ts">
import type { CatalogueEntry, DesignAxisOption, DesignAxisProposal, DesignEstimate } from '@shared-types/generated';
import WizardEstimates from '../WizardEstimates.vue';
import WizardNumber from '../WizardNumber.vue';
import type { AxisDesign, EndstopChoice } from '@shared-types/generated';
import type { AxisPart } from '../../../composables/use_axis_choices';
import WizardAxisComparison from './WizardAxisComparison.vue';
import WizardAxisPickers from './WizardAxisPickers.vue';

type Axis = 'x' | 'y' | 'z';
const props = defineProps<{
    mode: 'cartesian' | 'linear_delta' | 'rotary_delta';
    axes: { id: Axis; value: number }[];
    tower_stroke: number;
    rotary_calibration: { key: string; label: string; value: number; min: number | null; max: number | null }[];
    entries: CatalogueEntry[];
    proposal: DesignAxisProposal | null;
    estimates: DesignEstimate[];
    axis_designs: AxisDesign[];
    disabled: boolean;
}>();
const emit = defineEmits<{
    travel: [axis: Axis, value: number];
    parameter: [key: string, value: number];
    compare: [axis_group: string];
    apply: [option: DesignAxisOption];
    part: [axis_group: string, part: AxisPart, id: string];
    endstop: [axis_group: string, end: 'min' | 'max', value: EndstopChoice];
}>();

function travel_label(axis: Axis): string {
    if (props.mode === 'linear_delta' && axis === 'z') return 'Z home height (mm)';
    if (props.mode === 'rotary_delta') return `${axis.toUpperCase()} work ${axis === 'z' ? 'height' : 'span'} (mm)`;
    return `${axis.toUpperCase()} ${props.mode === 'linear_delta' ? 'span' : 'travel'} (mm)`;
}
</script>

<style scoped>
.travel { display: grid; gap: .5rem; }
.travel p { margin: 0; }
</style>
