<template>
  <section class="extras" aria-label="Overrides, temperatures and macros" data-testid="control-extras">
    <label>Speed override
      <select :disabled="disabled" data-testid="control-override" @change="emit('send', [override_line(Number(($event.target as HTMLSelectElement).value))])">
        <option v-for="percent in OVERRIDES" :key="percent" :value="percent" :selected="percent === 100">{{ percent }} %</option>
      </select>
    </label>
    <div v-if="is_printer" class="extras__row" role="group" aria-label="Temperatures">
      <label v-for="heater in HEATERS" :key="heater.id">{{ heater.label }} °C
        <input type="number" min="0" :max="heater.max" value="0" :disabled="disabled" :data-testid="`temperature-${heater.id}`" @change="set_temperature(heater.id, ($event.target as HTMLInputElement).valueAsNumber)">
      </label>
    </div>
    <div v-if="is_printer" class="extras__row" role="group" aria-label="Material presets">
      <Button v-for="preset in MATERIAL_PRESETS" :key="preset.name" size="small" severity="secondary" :label="preset.name" :title="`Hot end ${preset.hotend_c} °C, bed ${preset.bed_c} °C`" :disabled="disabled" :data-testid="`preset-${preset.name}`" @click="emit('send', [temperature_line('hotend', preset.hotend_c), temperature_line('bed', preset.bed_c)])" />
    </div>
    <div class="extras__row" role="group" aria-label="Macros">
      <Button v-for="macro in macros" :key="macro.name" size="small" severity="secondary" :label="macro.name" :title="macro.lines" :disabled="disabled" :data-testid="`macro-${macro.name}`" @click="emit('send', macro_lines(macro))" />
    </div>
    <p v-if="has_keypad" data-testid="control-keypad">Keypad: numeric keys 1 to 9 run these buttons in order.</p>
    <details>
      <summary>Edit macros</summary>
      <form class="extras__form" @submit.prevent="add">
        <input v-model="name" aria-label="Macro name" placeholder="Name" maxlength="30" data-testid="macro-name">
        <textarea v-model="lines" aria-label="Macro commands, one per line" rows="3" data-testid="macro-lines" />
        <Button type="submit" size="small" label="Save macro" data-testid="macro-save" />
      </form>
      <ul><li v-for="macro in macros" :key="macro.name">{{ macro.name }} <Button size="small" text label="Remove" :aria-label="`Remove macro ${macro.name}`" @click="remove(macro.name)" /></li></ul>
    </details>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { onBeforeUnmount, onMounted, ref } from 'vue';

// Ours
import { MATERIAL_PRESETS } from '../../workshop/temperature_history';
import { keypad_macro, load_macros, macro_lines, override_line, save_macros, temperature_line } from '../../workshop/macros';

/** Inputs. */
interface Props {
    /** Nothing can be sent now. */
    disabled: boolean;
    /** The machine has a hot end and a bed. */
    is_printer: boolean;
    /** A macro keypad is in the workshop. */
    has_keypad: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ send: [lines: string[]] }>();

const OVERRIDES = [25, 50, 75, 100, 125, 150, 200];
const HEATERS = [{ id: 'hotend', label: 'Hot end', max: 300 }, { id: 'bed', label: 'Bed', max: 120 }] as const;
const macros = ref(load_macros(window.localStorage));
const name = ref('');
const lines = ref('');

function on_key(event: KeyboardEvent): void {
    if (!props.has_keypad || props.disabled || event.repeat) return;
    const macro = keypad_macro(event.code, (event.target as Element | null)?.tagName ?? '', macros.value);
    if (macro === null) return;
    event.preventDefault();
    emit('send', macro_lines(macro));
}
onMounted(() => window.addEventListener('keydown', on_key));
onBeforeUnmount(() => window.removeEventListener('keydown', on_key));

function set_temperature(heater: 'hotend' | 'bed', celsius: number): void {
    if (Number.isFinite(celsius)) emit('send', [temperature_line(heater, celsius)]);
}
function add(): void {
    const wanted = name.value.trim();
    if (wanted === '' || lines.value.trim() === '') return;
    macros.value = [...macros.value.filter(macro => macro.name !== wanted), { name: wanted, lines: lines.value }];
    save_macros(window.localStorage, macros.value);
    name.value = '';
    lines.value = '';
}
function remove(wanted: string): void {
    macros.value = macros.value.filter(macro => macro.name !== wanted);
    save_macros(window.localStorage, macros.value);
}
</script>

<style scoped>
.extras { display: grid; gap: 0.4rem; font-size: 0.85rem; }
.extras__row { display: flex; flex-wrap: wrap; gap: 0.5rem; }
.extras input[type='number'] { width: 5rem; }
.extras__form { display: grid; gap: 0.3rem; margin-top: 0.3rem; }
</style>
