<template>
  <section class="preferences" aria-labelledby="preferences-title" data-testid="ui-preferences">
    <h3 id="preferences-title">Display and controls</h3>
    <label v-for="field in choice_fields" :key="field.key">
      <span>{{ field.label }}</span>
      <select :value="store.value[field.key]" :disabled="!store.is_loaded" @change="change_choice(field, $event)">
        <option v-for="option in field.options" :key="option.value" :value="option.value">{{ option.label }}</option>
      </select>
    </label>
    <label>
      <input type="checkbox" :checked="store.value.is_trail_enabled" :disabled="!store.is_loaded" @change="change_toggle('is_trail_enabled', $event)">
      Show the live toolpath trail
    </label>
    <label>
      <input type="checkbox" :checked="store.value.confirm_destructive" :disabled="!store.is_loaded" @change="change_toggle('confirm_destructive', $event)">
      Ask before deleting a recording
    </label>
    <label>
      <input type="checkbox" :checked="store.value.developer_mode" :disabled="!store.is_loaded" @change="change_toggle('developer_mode', $event)">
      Developer diagnostics
    </label>
    <p v-if="!store.is_loaded" role="status">Loading display preferences…</p>
    <p v-else-if="store.load_error" role="alert">{{ store.load_error }}</p>
    <p v-if="store.saving_state === 'error'" role="alert">Browser preferences could not be saved.</p>
    <p v-if="store.saving_state === 'pending' || store.saving_state === 'saving'" role="status">Saving display preferences…</p>
  </section>
</template>

<script setup lang="ts">
// Ours
import type { UiPreferences } from '../../persistence/ui_preferences';
import { use_ui_preferences_store } from '../../stores/ui_preferences';

type ChoiceKey = 'theme_variant' | 'density' | 'length_unit' | 'feed_unit' | 'temperature_unit' | 'camera_refresh_fps' | 'viewport_quality';
type ChoiceField = {
    [Key in ChoiceKey]: { key: Key; label: string; options: { value: UiPreferences[Key]; label: string }[] };
}[ChoiceKey];

const choice_fields: ChoiceField[] = [
    { key: 'theme_variant', label: 'Theme', options: [
        { value: 'dark', label: 'Dark' }, { value: 'dark-high-contrast', label: 'Dark high contrast' },
    ] },
    { key: 'density', label: 'Shell spacing', options: [
        { value: 'comfortable', label: 'Comfortable' }, { value: 'compact', label: 'Compact' },
    ] },
    { key: 'length_unit', label: 'Length', options: [
        { value: 'mm', label: 'Millimetres' }, { value: 'inch', label: 'Inches' },
    ] },
    { key: 'feed_unit', label: 'Feed rate', options: [
        { value: 'mm/min', label: 'Millimetres per minute' }, { value: 'mm/s', label: 'Millimetres per second' },
        { value: 'inch/min', label: 'Inches per minute' },
    ] },
    { key: 'temperature_unit', label: 'Temperature', options: [
        { value: 'C', label: 'Celsius' }, { value: 'F', label: 'Fahrenheit' },
    ] },
    { key: 'viewport_quality', label: 'Simulation graphics quality', options: [
        { value: 'auto', label: 'Automatic' }, { value: 'high', label: 'High' },
        { value: 'medium', label: 'Medium' }, { value: 'low', label: 'Low' },
    ] },
    { key: 'camera_refresh_fps', label: 'Camera refresh rate', options: [
        { value: 1, label: '1 frame/s' }, { value: 2, label: '2 frames/s' }, { value: 5, label: '5 frames/s' }, { value: 10, label: '10 frames/s' },
    ] },
];

const store = use_ui_preferences_store();
void store.load();

/** Applies one selected option from a closed list. */
function change_choice(field: ChoiceField, event: Event): void {
    const input = event.target;
    if (!(input instanceof HTMLSelectElement)) return;
    const selected = field.options.find(option => String(option.value) === input.value);
    if (selected !== undefined) store.update({ [field.key]: selected.value });
}

/** Applies an immediate browser preference toggle. */
function change_toggle(key: 'is_trail_enabled' | 'confirm_destructive' | 'developer_mode', event: Event): void {
    if (event.target instanceof HTMLInputElement) store.update({ [key]: event.target.checked });
}
</script>

<style scoped>
.preferences { display: grid; gap: 0.6rem; }
.preferences h3 { margin: 0 0 0.2rem; }
.preferences label { display: flex; flex-wrap: wrap; align-items: center; gap: 0.35rem 0.75rem; }
.preferences label span { min-inline-size: 9.5rem; }
.preferences select { background: var(--p-form-field-background); color: var(--p-form-field-color); border: 1px solid var(--p-form-field-border-color); padding: 0.25rem 0.35rem; border-radius: 0.25rem; }
.preferences p { margin: 0; }
</style>
