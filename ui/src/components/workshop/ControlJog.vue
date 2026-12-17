<template>
  <div class="jog">
    <div class="jog__settings">
      <label>Step
        <select v-model.number="step_mm" aria-label="Jog step in millimetres" data-testid="jog-step"><option v-for="step in STEPS" :key="step" :value="step">{{ step }} mm</option></select>
      </label>
      <label>Feed
        <select v-model.number="feed" aria-label="Jog feed in millimetres per minute" data-testid="jog-feed"><option v-for="f in FEEDS" :key="f" :value="f">{{ f }} mm/min</option></select>
      </label>
    </div>
    <div class="jog__keys" role="group" tabindex="0" aria-label="Jog. Press for one step, hold to keep moving. With this pad focused, arrows move X and Y, Page Up and Down move Z." data-testid="jog-pad" @keydown="on_key">
      <Button v-for="key in KEYS" :key="key.id" size="small" :label="key.label" :disabled="!is_enabled && !is_held(key)" :aria-label="key.name" :data-testid="`jog-${key.id}`"
        @pointerdown="event => event.button === 0 && is_enabled && jog.press(key.axis, key.direction, event.pointerId)" @click="event => event.detail === 0 && jog.step(key.axis, key.direction)" />
    </div>
    <div class="jog__row" role="group" aria-label="Homing">
      <Button size="small" label="Home" :disabled="!can_home" data-testid="control-home" @click="emit('send', HOME)" />
      <Button v-for="axis in AXES" :key="axis" size="small" severity="secondary" :label="`Home ${axis}`" :disabled="!can_home || is_grbl === null" :data-testid="`control-home-${axis.toLowerCase()}`" @click="emit('send', home_axis_line(axis, is_grbl === true))" />
      <Button size="small" severity="secondary" label="Lift Z 20 mm" :disabled="!is_enabled" data-testid="control-lift-z" @click="emit('send', jog_line('Z', 20, feed))" />
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { inject, ref, watch } from 'vue';

// Ours
import { HOME, home_axis_line, jog_line, pendant_can_jog } from '../../workshop/control_commands';
import type { JogAxis, MachineState } from '../../workshop/control_commands';
import { desktop_surface } from '../../workshop/desktop_surface';
import { use_hold_jog } from '../../workshop/use_hold_jog';

/** The jog pad and homing buttons of the control program. */
interface Props {
    /** Whether the board is connected. */
    is_linked: boolean;
    /** Whether a jog may begin: connected and standing still. */
    is_enabled: boolean;
    can_home: boolean;
    /** The board's grbl mode, or null while its configuration is unread. */
    is_grbl: boolean | null;
    machine_state: MachineState | null;
}
const props = defineProps<Props>();
const emit = defineEmits<{ send: [line: string] }>();

interface JogKey { id: string; label: string; name: string; axis: JogAxis; direction: 1 | -1 }
const KEYS: readonly JogKey[] = [
    { id: 'y-plus', label: 'Y+', name: 'Jog Y positive', axis: 'Y', direction: 1 },
    { id: 'x-minus', label: 'X-', name: 'Jog X negative', axis: 'X', direction: -1 },
    { id: 'x-plus', label: 'X+', name: 'Jog X positive', axis: 'X', direction: 1 },
    { id: 'y-minus', label: 'Y-', name: 'Jog Y negative', axis: 'Y', direction: -1 },
    { id: 'z-plus', label: 'Z+', name: 'Jog Z positive', axis: 'Z', direction: 1 },
    { id: 'z-minus', label: 'Z-', name: 'Jog Z negative', axis: 'Z', direction: -1 },
];
const AXES: readonly JogAxis[] = ['X', 'Y', 'Z'];
const ARROWS: Readonly<Record<string, [JogAxis, 1 | -1] | undefined>> = { ArrowLeft: ['X', -1], ArrowRight: ['X', 1], ArrowUp: ['Y', 1], ArrowDown: ['Y', -1], PageUp: ['Z', 1], PageDown: ['Z', -1] };
const STEPS = [0.1, 1, 10, 100];
const FEEDS = [300, 1000, 3000, 6000];
const step_mm = ref(10);
const feed = ref(3000);
const jog = use_hold_jog({ enabled: may_jog, send: line => emit('send', line), step_mm: () => step_mm.value, feed: () => feed.value, machine_state: () => props.machine_state });

/** A jog begins on a machine that stands still. Once it runs the machine reports motion, so only a lost link or a halt ends it. */
function may_jog(): boolean {
    if (!jog.is_running.value) return props.is_enabled;
    return props.is_linked && props.machine_state !== null && pendant_can_jog(props.machine_state);
}

watch(() => props.machine_state, current => {
    if (current === 'alarm' || current === null) jog.stop();
});

// A held button belongs to the window with the keyboard. Another window, the title bar or minimising ends it.
const surface = inject(desktop_surface, null);
watch(() => surface?.is_active.value, is_active => { if (is_active === false) jog.stop(); }, { flush: 'sync' });
watch(() => surface?.title_presses.value, () => jog.stop(), { flush: 'sync' });

/** The button being held stays enabled while the machine reports that it is moving. */
function is_held(key: JogKey): boolean { return jog.held.value?.axis === key.axis && jog.held.value.direction === key.direction; }

/** Arrow keys jog one step per press while the pad has the focus. */
function on_key(event: KeyboardEvent): void {
    const move = ARROWS[event.key];
    if (move === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    if (props.is_enabled && !event.repeat) jog.step(move[0], move[1]);
}
</script>

<style scoped>
.jog { display: grid; gap: 0.4rem; }
.jog__settings label { font-size: 0.8rem; opacity: 0.85; display: inline-flex; gap: 0.35rem; align-items: center; margin-right: 0.75rem; }
.jog__keys { display: grid; grid-template-columns: repeat(3, 4rem); gap: 0.3rem; width: max-content; touch-action: none; }
.jog__row { display: flex; gap: 0.4rem; flex-wrap: wrap; }
</style>
