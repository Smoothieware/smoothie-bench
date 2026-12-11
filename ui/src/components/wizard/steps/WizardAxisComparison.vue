<template>
  <section class="axis-comparison" aria-labelledby="axis-comparison-label">
    <h3 id="axis-comparison-label">Compare drive calibration</h3>
    <div class="axis-comparison__controls">
      <label v-if="!coupled">
        <span>Axis for comparison</span>
        <select v-model="axis" class="p-inputtext p-component" :disabled="disabled">
          <option value="x">X</option><option value="y">Y</option><option value="z">Z</option>
        </select>
      </label>
      <Button outlined :label="coupled ? 'Compare tower drives' : 'Compare axis drives'"
        :disabled="disabled" @click="emit('compare', group)" />
    </div>
    <div v-if="matching" aria-live="polite" class="axis-comparison__result">
      <p>{{ matching.basis }}</p>
      <p v-if="matching.current">{{ describe('Current', matching.current) }}</p>
      <p v-else>The current axis choices have no supported pulse calibration.</p>
      <ul v-if="matching.options.length">
        <li v-for="option in matching.options" :key="option.axis.drive.catalogue_id">
          <strong>{{ name(option.axis.drive.catalogue_id) }} · {{ name(option.axis.motor.catalogue_id) }}</strong>
          <small>{{ scale(option) }}</small>
          <Button size="small" text label="Use calibration" :disabled="disabled" @click="emit('apply', option)" />
        </li>
      </ul>
      <p v-else>No alternative has a supported pulse calibration with the selected guide and axis settings.</p>
    </div>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import type { CatalogueEntry, DesignAxisOption, DesignAxisProposal } from '@shared-types/generated';

const props = defineProps<{ entries: CatalogueEntry[]; proposal: DesignAxisProposal | null; disabled: boolean; coupled?: boolean }>();
const emit = defineEmits<{ compare: [axis_group: string]; apply: [option: DesignAxisOption] }>();
const axis = ref<'x' | 'y' | 'z'>('x');
const group = computed(() => props.coupled ? 'towers' : axis.value);
const matching = computed(() => props.proposal?.axis_group === group.value ? props.proposal : null);

/** Resolves catalogue labels from the same versioned entries that produced the proposal. */
function name(id: string): string {
    return props.entries.find(entry => entry.id === id)?.name ?? id;
}

/** Describes pulse spacing and the pulse-limited ceiling for one calibration. */
function scale(option: DesignAxisOption): string {
    const goal = option.meets_resolution ? 'meets pulse target' : 'coarser than pulse target';
    return `${option.steps_per_mm.toFixed(1)} pulses/mm · ${option.resolution_mm.toPrecision(3)} mm/pulse · ${option.firmware_ceiling_mm_s.toFixed(1)} mm/s pulse ceiling · ${goal}`;
}

/** Labels the active drive and motor in the same terms as the alternatives. */
function describe(label: string, option: DesignAxisOption): string {
    return `${label} ${name(option.axis.drive.catalogue_id)} with ${name(option.axis.motor.catalogue_id)}. ${scale(option)}`;
}
</script>

<style scoped>
.axis-comparison { border-top: 1px solid var(--p-content-border-color); margin-top: .4rem; padding-top: .6rem; }
.axis-comparison h3 { margin: 0 0 .55rem; font-size: .96rem; }
.axis-comparison__controls { display: flex; flex-wrap: wrap; align-items: end; gap: .55rem; }
.axis-comparison__controls label { display: grid; gap: .25rem; }
.axis-comparison__result { display: grid; gap: .45rem; margin-top: .65rem; }
.axis-comparison__result p, .axis-comparison__result ul { margin: 0; }
.axis-comparison__result ul { display: grid; gap: .4rem; list-style: none; padding: 0; }
.axis-comparison__result li { display: grid; align-items: start; gap: .25rem; padding: .5rem; border: 1px solid var(--p-content-border-color); border-radius: .4rem; }
.axis-comparison__result li small { font-size: .8rem; color: var(--p-text-muted-color); }
.axis-comparison__result li button { justify-self: start; }
</style>
