<template>
  <div class="spindle-step">
    <label class="spindle-step__field">
      <span>Head tool</span>
      <select class="p-inputtext p-component" :value="selected?.id" :disabled="disabled" @change="choose">
        <option value="" :selected="selected === undefined" disabled>Choose a head tool</option>
        <option v-for="entry in entries" :key="entry.id" :value="entry.id" :disabled="entry.requires.length > 0 || entry.requires_any_of.length > 0">
          {{ entry.name }}
        </option>
      </select>
    </label>
    <p v-if="selected" class="spindle-step__support">{{ selected.support_note }}</p>
    <label v-if="selected?.params.some(parameter => parameter.detailed)">
      <input v-model="detailed" type="checkbox"> Show detailed fields
    </label>
    <div v-if="selected" class="spindle-step__parameters">
      <template v-for="parameter in selected.params.filter(parameter => !parameter.detailed || detailed)" :key="parameter.key">
        <label v-if="parameter.choices.length" class="spindle-step__field">
          <span>{{ parameter.label }}</span>
          <select class="p-inputtext p-component" :disabled="disabled" :value="String(current(parameter))"
            @change="choose_parameter(parameter, $event)">
            <option v-for="choice in parameter.choices" :key="String(choice)" :value="String(choice)">{{ choice }}</option>
          </select>
        </label>
        <WizardNumber v-else-if="typeof parameter.default === 'number'" :label="field_label(parameter)"
          :value="Number(current(parameter))" :min="parameter.min" :max="parameter.max"
          :step="parameter.integral ? 1 : undefined" :disabled="disabled" @input="emit('parameter', parameter.key, $event)" />
        <label v-else-if="typeof parameter.default === 'boolean'">
          <input type="checkbox" :checked="current(parameter) === true" :disabled="disabled"
            @change="toggle_parameter(parameter.key, $event)"> {{ parameter.label }}
        </label>
        <label v-else class="spindle-step__field">
          <span>{{ field_label(parameter) }}</span>
          <input class="p-inputtext p-component" type="text" :value="current(parameter)" :disabled="disabled"
            @change="text_parameter(parameter.key, $event)">
        </label>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';

// Ours
import type { CatalogueEntry, CatalogueParameter, CatalogueValue, ToolChoice } from '@shared-types/generated';
import WizardNumber from '../WizardNumber.vue';

const props = defineProps<{ entries: CatalogueEntry[]; model: ToolChoice | undefined; disabled: boolean }>();
const emit = defineEmits<{ tool: [id: string]; parameter: [key: string, value: CatalogueValue] }>();
const detailed = ref(false);
const selected = computed(() => props.entries.find(entry => entry.id === props.model?.catalogue_id));

/** Looks up the currently configured value, showing the catalogue default for unanswered fields. */
function current(parameter: CatalogueParameter): CatalogueValue {
    return props.model?.params[parameter.key] ?? parameter.default;
}

/** Appends the catalogue's unit to the numeric field label. */
function field_label(parameter: CatalogueParameter): string {
    return parameter.unit ? `${parameter.label} (${parameter.unit})` : parameter.label;
}

/** Chooses the head tool that will be evaluated. */
function choose(event: Event): void {
    if (event.target instanceof HTMLSelectElement) emit('tool', event.target.value);
}

/** Sends the typed catalogue choice even though native option values are strings. */
function choose_parameter(parameter: CatalogueParameter, event: Event): void {
    const target = event.target;
    if (!(target instanceof HTMLSelectElement)) return;
    const choice = parameter.choices.find(value => String(value) === target.value);
    if (choice !== undefined) emit('parameter', parameter.key, choice);
}

/** Applies a checkbox parameter. */
function toggle_parameter(key: string, event: Event): void {
    if (event.target instanceof HTMLInputElement) emit('parameter', key, event.target.checked);
}

/** Applies a text parameter. */
function text_parameter(key: string, event: Event): void {
    if (event.target instanceof HTMLInputElement) emit('parameter', key, event.target.value);
}
</script>

<style scoped>
.spindle-step { display: grid; gap: .75rem; }
.spindle-step__field { display: grid; gap: .35rem; min-width: 0; }
.spindle-step__field select, .spindle-step__field input { width: 100%; min-width: 0; }
.spindle-step__parameters { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: .75rem; }
.spindle-step__support { margin: 0; font-size: .88rem; color: var(--p-text-muted-color); }
</style>
