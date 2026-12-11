<template>
  <section class="pickers" aria-label="Axis parts">
    <p v-if="axes.length === 0">Axis parts appear once the design has axes.</p>
    <fieldset v-for="axis in axes" :key="axis.axis_group" class="pickers__axis">
      <legend>Axis {{ axis.axis_group.toUpperCase() }}</legend>
      <label v-for="part in PARTS" :key="part.key">
        <span>{{ part.label }}</span>
        <select :aria-label="`${part.label} of axis ${axis.axis_group}`" :value="axis[part.key].catalogue_id" :disabled="disabled"
          @change="emit('part', axis.axis_group, part.key, ($event.target as HTMLSelectElement).value)">
          <option v-for="entry in options(part.key)" :key="entry.id" :value="entry.id">{{ entry.name }}</option>
        </select>
      </label>
      <label v-for="end in ENDS" :key="end.key">
        <span>{{ end.label }}</span>
        <select :aria-label="`${end.label} of axis ${axis.axis_group}`" :value="axis[end.field]" :disabled="disabled"
          @change="emit('endstop', axis.axis_group, end.key, ($event.target as HTMLSelectElement).value as EndstopChoice)">
          <option v-for="kind in KINDS" :key="kind" :value="kind">{{ kind }}</option>
        </select>
      </label>
    </fieldset>
  </section>
</template>

<script setup lang="ts">
// Ours
import type { AxisDesign, CatalogueEntry, EndstopChoice } from '@shared-types/generated';
import type { AxisPart } from '../../../composables/use_axis_choices';

const props = defineProps<{ axes: AxisDesign[]; entries: CatalogueEntry[]; disabled: boolean }>();
const emit = defineEmits<{
    part: [axis_group: string, part: AxisPart, id: string];
    endstop: [axis_group: string, end: 'min' | 'max', value: EndstopChoice];
}>();

const PARTS = [{ key: 'drive', label: 'Drive' }, { key: 'guide', label: 'Guide' }, { key: 'motor', label: 'Motor' }] as const;
const ENDS = [
    { key: 'min', field: 'endstop_min', label: 'Minimum switch' },
    { key: 'max', field: 'endstop_max', label: 'Maximum switch' },
] as const;
const KINDS: EndstopChoice[] = ['none', 'mechanical', 'optical', 'inductive'];

/** Catalogue entries of one part category. */
function options(part: AxisPart): CatalogueEntry[] {
    return props.entries.filter(entry => entry.category === part);
}
</script>

<style scoped>
.pickers { display: grid; gap: .5rem; }
.pickers__axis { display: grid; gap: .35rem; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: .5rem; }
.pickers label { display: grid; gap: .15rem; }
</style>
