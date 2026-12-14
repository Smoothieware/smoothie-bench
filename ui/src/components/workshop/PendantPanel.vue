<template>
  <div class="pendant" :class="{ 'pendant--clear': is_clear }" role="dialog" :aria-modal="!is_clear" :aria-label="`${name}, linked to ${machine_name ?? 'no machine'}`" data-testid="pendant" tabindex="-1" @keydown.esc="emit('close')" @keydown="on_key">
    <div class="pendant__body">
      <header>
        <strong>{{ name }}</strong>
        <span :data-state="state" data-testid="pendant-state">{{ machine_name === null ? 'no machine to control' : state_text }}</span>
      </header>
      <div v-if="battery !== null" class="pendant__row" data-testid="pendant-battery">
        <span>Battery {{ Math.round(battery * 100) }}%</span>
        <Button size="small" severity="secondary" label="Replace battery" data-testid="pendant-battery-replace" @click="set_battery(1)" />
      </div>
      <p class="pendant__display" data-testid="pendant-display" aria-live="off">
        <template v-if="is_dead">battery empty</template>
        <template v-else-if="position !== null">X {{ position[0].toFixed(3) }}  Y {{ position[1].toFixed(3) }}  Z {{ position[2].toFixed(3) }}</template>
        <template v-else>-- no position --</template>
      </p>
      <p class="pendant__display pendant__display--small" data-testid="pendant-display-extra" aria-live="off">F {{ shown.feed }}%  S {{ shown.spindle }}%  {{ shown.mode }}</p>
      <div class="pendant__row" role="radiogroup" aria-label="Axis">
        <Button v-for="a in AXES" :key="a" size="small" :label="a" :severity="axis === a ? 'primary' : 'secondary'" role="radio" :aria-checked="axis === a" :data-testid="`pendant-axis-${a}`" @click="axis = a" />
      </div>
      <div class="pendant__row" role="radiogroup" aria-label="Step">
        <Button v-for="s in STEPS" :key="s" size="small" :label="`${s}`" :severity="step === s ? 'primary' : 'secondary'" role="radio" :aria-checked="step === s" :data-testid="`pendant-step-${s}`" @click="step = s" />
      </div>
      <div ref="wheel" class="pendant__wheel" role="slider" tabindex="0" aria-label="Handwheel: scroll, drag or use the arrow keys" :aria-valuenow="clicks" aria-valuemin="-1000" aria-valuemax="1000"
        data-testid="pendant-wheel" :style="{ transform: `rotate(${clicks * 6}deg)` }" @wheel.prevent="on_wheel" @pointerdown="drag_start" @pointermove="drag_move" @pointerup="drag_end" @keydown.left.stop.prevent="turn(-1)" @keydown.right.stop.prevent="turn(1)" />
      <div class="pendant__row">
        <Button size="small" label="Home" :disabled="!can.home || !is_ready" data-testid="pendant-home" @click="link.send_line(HOME)" />
        <Button size="small" severity="secondary" label="Hold" :disabled="!can.hold || !is_ready" data-testid="pendant-hold" @click="link.send_line(HOLD)" />
        <Button size="small" severity="secondary" label="Resume" :disabled="!can.resume || !is_ready" data-testid="pendant-resume" @click="link.send_line(RESUME)" />
        <Button size="small" severity="danger" label="STOP" :disabled="!is_ready" aria-label="Emergency stop" data-testid="pendant-stop" @click="link.send_line(ABORT)" />
      </div>
      <p v-if="held !== null" class="pendant__held" role="status" data-testid="pendant-held">{{ held }}</p>
      <PendantKeys :map="key_map" :disabled="!is_ready" @press="press_key" @edit="edit_key" />
      <Button size="small" text label="Close (Esc)" @click="emit('close')" />
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref, toRef, watch } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import { ABORT, HOLD, HOME, RESUME, allowed, jog_line, pendant_can_jog } from '../../workshop/control_commands';
import { bench_sound } from '../../sound';
import type { JogAxis } from '../../workshop/control_commands';
import { wheel_to_distance } from '../../workshop/links';
import { STOP_JOG, continuous_jog_line } from '../../workshop/control_commands';
import { TickMerger, display_of, load_map, press, save_map } from '../../workshop/pendant_map';
import type { PendantContext, PendantMap, WheelMode } from '../../workshop/pendant_map';
import { use_battery } from '../../workshop/use_battery';
import { use_board_link } from '../../workshop/use_board_link';
import PendantKeys from './PendantKeys.vue';

/** Inputs. */
interface Props {
    /** Name of the pendant. */
    name: string;
    /** The pendant item, for its battery. */
    item_id: string;
    /** Name of the machine it controls, or null. */
    machine_name: string | null;
    /** The board of that machine when it is switched on. */
    board: BoardView | null;
    /** Over the machine view: the machine stays sharp and its camera usable beside the pendant. */
    is_clear?: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ close: [] }>();

const AXES: JogAxis[] = ['X', 'Y', 'Z'];
const STEPS = [0.01, 0.1, 1, 10];
/** Jog speed of the wheel in mm/min (a pendant jogs at a fixed, modest feed). */
const WHEEL_FEED = 3000;
/** Degrees of drag that make one wheel click. */
const DEGREES_PER_CLICK = 6;
const axis = ref<JogAxis>('X');
const step = ref(0.1);
const clicks = ref(0);
const wheel = ref<HTMLElement | null>(null);
const link = use_board_link(toRef(props, 'board'));
link.start();
const { state, position, machine_state, held } = link;
const can = computed(() => allowed(machine_state.value));
const { battery, is_dead, set_battery } = use_battery(toRef(props, 'item_id'));
// A pendant with an empty battery sends nothing and shows nothing.
const is_ready = computed(() => state.value === 'connected' && !is_dead.value);
const state_text = computed(() => (props.board === null ? 'machine is off' : ({ idle: 'not connected', connecting: 'connecting...', connected: 'connected', closed: 'disconnected' })[state.value]));

const mode = ref<WheelMode>('step');
const context = ref<PendantContext>({ feed: 100, spindle: 100, spindle_on: false, state: null, play_line: null });
const key_map = ref<PendantMap>(load_map(localStorage, props.machine_name ?? 'none'));
const shown = computed(() => display_of(position.value, { ...context.value, state: machine_state.value }, mode.value));
const merger = new TickMerger();
let flush_timer: ReturnType<typeof setTimeout> | null = null;
let stop_timer: ReturnType<typeof setTimeout> | null = null;
/** Clicks closer than this are merged into one jog. */
const MERGE_MS = 50;
/** A continuous jog ends this long after the last click. */
const HOLD_MS = 200;
let running_continuous = false;

function flush(): void {
    flush_timer = null;
    const clicks_now = merger.take();
    if (clicks_now === null) return;
    link.send_line(jog_line(axis.value, wheel_to_distance(clicks_now, step.value), WHEEL_FEED));
    if (merger.size > 0) flush_timer = setTimeout(flush, MERGE_MS);
}
function turn(direction: number): void {
    if (!is_ready.value || !pendant_can_jog(machine_state.value)) return;
    clicks.value = Math.max(-1000, Math.min(1000, clicks.value + direction));
    if (mode.value === 'continuous') {
        if (!running_continuous) { running_continuous = true; link.send_line(continuous_jog_line(axis.value, direction > 0 ? 1 : -1, WHEEL_FEED)); }
        if (stop_timer !== null) clearTimeout(stop_timer);
        stop_timer = setTimeout(() => { running_continuous = false; link.send_line(STOP_JOG); }, HOLD_MS);
        return;
    }
    merger.add(direction);
    flush_timer ??= setTimeout(flush, MERGE_MS);
}
watch(clicks, () => bench_sound.play('wheel'));
function press_key(id: string, fn_held: boolean): void {
    const result = press(id, fn_held, { ...context.value, state: machine_state.value }, key_map.value);
    context.value = result.context;
    if (result.mode !== null) mode.value = result.mode;
    for (const line of result.lines) link.send_line(line);
}
function edit_key(key: string, text: string): void {
    const next = { ...key_map.value };
    if (text.trim() === '') delete next[key]; else next[key] = text;
    key_map.value = next;
    save_map(localStorage, props.machine_name ?? 'none', next);
}
function on_wheel(event: WheelEvent): void { turn(event.deltaY < 0 ? 1 : -1); }

let drag_angle: number | null = null;
function angle_of(event: PointerEvent): number {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return Math.atan2(event.clientY - (rect.top + rect.height / 2), event.clientX - (rect.left + rect.width / 2)) * 180 / Math.PI;
}
function drag_start(event: PointerEvent): void { drag_angle = angle_of(event); (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); }
function drag_move(event: PointerEvent): void {
    if (drag_angle === null) return;
    const now = angle_of(event);
    let delta = now - drag_angle;
    if (delta > 180) delta -= 360;
    if (delta < -180) delta += 360;
    if (Math.abs(delta) >= DEGREES_PER_CLICK) { turn(Math.sign(delta)); drag_angle = now; }
}
function drag_end(): void { drag_angle = null; }

/** X, Y, Z choose the axis; 1 to 4 choose the step; the arrows turn the wheel. */
function on_key(event: KeyboardEvent): void {
    const key = event.key.toUpperCase();
    if (key === 'X' || key === 'Y' || key === 'Z') axis.value = key;
    else if (['1', '2', '3', '4'].includes(event.key)) step.value = STEPS[Number(event.key) - 1] ?? step.value;
    else if (event.key === 'ArrowRight' || event.key === 'ArrowUp') turn(1);
    else if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') turn(-1);
}
</script>

<style scoped>
.pendant { position: absolute; inset: 0; display: flex; background: rgba(10, 11, 14, 0.55); backdrop-filter: blur(3px) saturate(0.6); z-index: 16; }
.pendant--clear { position: fixed; background: none; backdrop-filter: none; pointer-events: none; }
.pendant--clear .pendant__body { pointer-events: auto; }
.pendant__body { width: min(22rem, 34%); min-width: 17rem; margin: auto 0 auto 2rem; background: #2d3138; border: 3px solid #444a55; border-radius: 22px; padding: 1.1rem; display: grid; gap: 0.7rem; justify-items: center; }
.pendant header { display: flex; justify-content: space-between; width: 100%; gap: 0.5rem; }
.pendant header span { font-size: 0.75rem; opacity: 0.75; }
.pendant__display { font-family: monospace; background: #0f1a12; color: #7bf0a0; padding: 0.4rem 0.6rem; border-radius: 4px; width: 100%; margin: 0; text-align: center; }
.pendant__held { margin: 0; font-size: 0.75rem; color: #f0c674; }
.pendant__display--small { font-size: 0.75rem; padding: 0.2rem 0.6rem; }
.pendant__row { display: flex; gap: 0.4rem; flex-wrap: wrap; justify-content: center; }
.pendant__wheel { width: 8rem; height: 8rem; border-radius: 50%; background: conic-gradient(from 0deg, #d9a441, #6b4f1d, #d9a441, #6b4f1d, #d9a441); border: 6px solid #1a1d22; cursor: grab; touch-action: none; }
.pendant__wheel:focus-visible { outline: 3px solid #4a90d9; outline-offset: 3px; }
@media (prefers-reduced-motion: no-preference) { .pendant__wheel { transition: transform 0.08s; } }
</style>
