<template>
  <div class="tool-form">
    <div v-if="entry.presets.length" class="tool-form__presets" role="group" aria-label="Presets">
      <Button v-for="preset in entry.presets" :key="preset.name" size="small" outlined :label="preset.name"
        :disabled="disabled" @click="apply(preset)" />
    </div>
    <label v-if="entry.params.some(parameter => parameter.detailed)">
      <input v-model="detailed" type="checkbox"> Show detailed fields
    </label>
    <div class="tool-form__parameters">
      <template v-for="parameter in visible" :key="parameter.key">
        <label v-if="parameter.choices.length" class="tool-form__field">
          <span>{{ parameter.label }}</span>
          <select class="p-inputtext p-component" :disabled="disabled" :value="String(current(parameter))"
            @change="choose(parameter, $event)">
            <option v-for="choice in parameter.choices" :key="String(choice)" :value="String(choice)">{{ choice }}</option>
          </select>
        </label>
        <WizardNumber v-else-if="typeof parameter.default === 'number'" :label="field_label(parameter)"
          :value="Number(current(parameter))" :min="parameter.min" :max="parameter.max"
          :step="parameter.integral ? 1 : undefined" :disabled="disabled" @input="emit('parameter', parameter.key, $event)" />
        <label v-else-if="typeof parameter.default === 'boolean'">
          <input type="checkbox" :checked="current(parameter) === true" :disabled="disabled"
            @change="emit('parameter', parameter.key, ($event.target as HTMLInputElement).checked)"> {{ parameter.label }}
        </label>
        <label v-else class="tool-form__field">
          <span>{{ field_label(parameter) }}</span>
          <input class="p-inputtext p-component" type="text" :value="String(current(parameter))" :disabled="disabled"
            @change="emit('parameter', parameter.key, ($event.target as HTMLInputElement).value)">
        </label>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import type { CatalogueEntry, CatalogueParameter, CataloguePreset, CatalogueValue, ToolChoice } from '@shared-types/generated';
import WizardNumber from '../WizardNumber.vue';

const props = defineProps<{ entry: CatalogueEntry; model: ToolChoice; disabled: boolean }>();
const emit = defineEmits<{ parameter: [key: string, value: CatalogueValue] }>();
const detailed = ref(false);
const visible = computed(() => props.entry.params.filter(parameter => !parameter.detailed || detailed.value));

/** The configured value, or the catalogue default for an unanswered field. */
function current(parameter: CatalogueParameter): CatalogueValue {
    return props.model.params[parameter.key] ?? parameter.default;
}

/** Appends the catalogue's unit to a numeric field label. */
function field_label(parameter: CatalogueParameter): string {
    return parameter.unit ? `${parameter.label} (${parameter.unit})` : parameter.label;
}

/** Applies every override of a named preset. */
function apply(preset: CataloguePreset): void {
    for (const [key, value] of Object.entries(preset.values)) if (value !== undefined) emit('parameter', key, value);
}

/** Sends the typed choice, because native option values are strings. */
function choose(parameter: CatalogueParameter, event: Event): void {
    const target = event.target;
    if (!(target instanceof HTMLSelectElement)) return;
    const choice = parameter.choices.find(value => String(value) === target.value);
    if (choice !== undefined) emit('parameter', parameter.key, choice);
}
</script>

<style scoped>
.tool-form { display: grid; gap: .75rem; }
.tool-form__presets { display: flex; flex-wrap: wrap; gap: .4rem; }
.tool-form__field { display: grid; gap: .35rem; min-width: 0; }
.tool-form__field select, .tool-form__field input { width: 100%; min-width: 0; }
.tool-form__parameters { display: grid; grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr)); gap: .75rem; }
</style>
