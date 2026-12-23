<template>
  <div class="keys" data-testid="pendant-keys">
    <div class="keys__grid">
      <Button v-for="b in PENDANT_BUTTONS" :key="b.id" size="small" :severity="b.id === 'fn' && fn_held ? 'primary' : 'secondary'" :disabled="(disabled && b.id !== 'fn') || unavailable(b.id)" :title="unavailable(b.id) ? 'This board has no independent spindle override' : undefined"  :aria-pressed="b.id === 'fn' ? fn_held : undefined"
        :data-testid="`pendant-key-${b.id}`" @click="on_click(b.id)" @pointerdown="hold_start(b.id)" @pointerup="hold_end" @pointerleave="hold_end" @pointercancel="hold_end">
        <span class="keys__label">{{ fn_held && b.fn_label !== null ? b.fn_label : b.label }}</span>
      </Button>
    </div>
    <details class="keys__edit">
      <summary>Edit keys</summary>
      <label>Key
        <select v-model="editing" data-testid="pendant-edit-key">
          <template v-for="b in PENDANT_BUTTONS" :key="b.id">
            <option v-if="b.id !== 'fn'" :value="b.id">{{ b.label }}</option>
            <option v-if="b.fn_label !== null" :value="`fn:${b.id}`">Fn + {{ b.label }} ({{ b.fn_label }})</option>
          </template>
        </select>
      </label>
      <textarea v-model="text" rows="3" aria-label="Command lines of the key" placeholder="Default" data-testid="pendant-edit-text" />
      <div class="keys__buttons">
        <Button size="small" label="Save key" data-testid="pendant-edit-save" @click="emit('edit', editing, text)" />
        <Button size="small" severity="secondary" label="Default" data-testid="pendant-edit-reset" @click="text = ''; emit('edit', editing, '')" />
      </div>
    </details>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { onBeforeUnmount, ref, watch } from 'vue';

// Ours
import { PENDANT_BUTTONS } from '../../workshop/pendant_map';
import { bench_sound } from '../../sound';
import type { PendantMap } from '../../workshop/pendant_map';

/** Inputs. */
interface Props {
    /** The edited mapping, to show the current text of the chosen key. */
    map: PendantMap;
    /** Keys other than Fn do nothing without a connected board. */
    disabled: boolean;
}
const props = defineProps<Props>();
/** Explicit macros remain usable even when the default override is unavailable. */
function unavailable(id: string): boolean {
    return !fn_held.value && (id === 'spindle_up' || id === 'spindle_down') && !props.map[id]?.trim();
}
const emit = defineEmits<{ press: [id: string, fn_held: boolean]; edit: [key: string, text: string] }>();

const fn_held = ref(false);
const editing = ref('safe_z');
const text = ref(props.map[editing.value] ?? '');
watch([editing, () => props.map], () => { text.value = props.map[editing.value] ?? ''; });

/** Keys that repeat while held, as the override keys of a pendant do. */
const REPEATING = ['feed_up', 'feed_down', 'spindle_up', 'spindle_down'];
const REPEAT_DELAY_MS = 500;
const REPEAT_MS = 150;
let delay: ReturnType<typeof setTimeout> | null = null;
let repeat: ReturnType<typeof setInterval> | null = null;
let has_repeated = false;

function hold_end(): void {
    if (delay !== null) clearTimeout(delay);
    if (repeat !== null) clearInterval(repeat);
    delay = null;
    repeat = null;
}
function hold_start(id: string): void {
    hold_end();
    has_repeated = false;
    if (props.disabled || fn_held.value || !REPEATING.includes(id)) return;
    delay = setTimeout(() => { repeat = setInterval(() => { has_repeated = true; emit('press', id, false); }, REPEAT_MS); }, REPEAT_DELAY_MS);
}
onBeforeUnmount(hold_end);

function on_click(id: string): void {
    // The release that ends a repeat also fires a click; the hold already did the stepping.
    if (has_repeated) { has_repeated = false; return; }
    bench_sound.play('key');
    if (id === 'fn') { fn_held.value = !fn_held.value; return; }
    emit('press', id, fn_held.value);
    fn_held.value = false;
}
</script>

<style scoped>
.keys { width: 100%; display: grid; gap: 0.4rem; }
.keys__grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 0.3rem; }
.keys__label { font-size: 0.7rem; }
.keys__edit { font-size: 0.75rem; display: grid; gap: 0.3rem; }
.keys__edit textarea, .keys__edit select { width: 100%; font-family: monospace; }
.keys__buttons { display: flex; gap: 0.4rem; }
</style>
