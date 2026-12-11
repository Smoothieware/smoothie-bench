<template>
  <details class="view-tools" data-testid="view-tools" @click.stop @pointerdown.stop @pointermove.stop>
    <summary>View tools</summary>
    <div class="view-tools__row">
      <button v-for="name in PRESETS" :key="name" type="button" :data-testid="`view-${name}`" @click="scene.set_view(name)">{{ name }}</button>
      <button type="button" data-testid="view-fit" @click="scene.frame_machine(); scene.invalidate()">fit</button>
    </div>
    <label v-if="tool_mm !== null"><input v-model="is_following" type="checkbox" data-testid="follow-tool"> Follow the tool</label>
    <div class="view-tools__row">
      <label>Section <select v-model="axis" data-testid="section-axis">
        <option :value="null">off</option><option :value="0">X</option><option :value="1">Y</option><option :value="2">Z</option>
      </select></label>
      <label v-if="axis !== null">up to <input v-model.number="offset" type="number" step="5" data-testid="section-offset"> mm</label>
    </div>
    <label><input v-model="is_measuring" type="checkbox" data-testid="measure"> Measure: click two points</label>
    <p v-if="is_measuring" role="status" data-testid="measure-readout">{{ readout }}</p>
    <fieldset class="view-tools__row" data-testid="overlays">
      <legend>Overlays</legend>
      <label><input v-model="show_grid" type="checkbox" data-testid="show-grid"> Floor grid</label>
      <label v-if="travel"><input v-model="show_travel" type="checkbox" data-testid="show-travel"> Travel limits</label>
      <label><input v-model="show_origin" type="checkbox" data-testid="show-origin"> Machine origin</label>
    </fieldset>
    <label v-if="cameras.length > 0"><input v-model="show_cameras" type="checkbox" data-testid="show-frusta"> Camera views</label>
    <p v-if="show_cameras && unplaced.length > 0">Not drawn (mounted on a moving part): {{ unplaced.join(', ') }}</p>
  </details>
</template>

<script setup lang="ts">
// External
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { Vector3 } from 'three';
import type { CameraDefinition } from '@shared-types/generated';

// Ours
import type { MachineScene } from '../three/MachineScene';
import { frustum_lines, frustum_segments, origin_axes, travel_box, travel_lines } from '../three/view_tools';

/** View presets, following the tool, a section cut, point-to-point measuring and camera outlines. */
const props = defineProps<{ scene: MachineScene; definition: object | null; tool_mm: [number, number, number] | null }>();
const cameras = computed<readonly CameraDefinition[]>(() => (props.definition as { cameras?: CameraDefinition[] } | null)?.cameras ?? []);
const PRESETS = ['top', 'front', 'right', 'iso'] as const;
const is_following = ref(false);
const axis = ref<0 | 1 | 2 | null>(null);
const offset = ref(0);
const is_measuring = ref(false);
const points = ref<Vector3[]>([]);
const show_cameras = ref(false);
const show_grid = ref(true);
const show_travel = ref(false);
const show_origin = ref(false);
const travel = computed(() => travel_box((props.definition as { axes?: { axis_id: string; min: number; max: number }[] } | null)?.axes ?? []));
let overlays: (ReturnType<typeof travel_lines> | ReturnType<typeof origin_axes>)[] = [];

/** Removes the travel box and origin axes. */
function clear_overlays(): void {
    for (const item of overlays.splice(0)) {
        item.removeFromParent();
        item.dispose();
    }
}
const drawn: ReturnType<typeof frustum_lines>[] = [];
const unplaced = computed(() => cameras.value.filter(camera => frustum_segments(camera) === null).map(camera => camera.name || camera.id));
const text = (point: Vector3): string => point.toArray().map(value => value.toFixed(2)).join(', ');
const readout = computed(() => {
    const [first, second] = points.value;
    if (!first) return 'Click the first point.';
    return second ? `${first.distanceTo(second).toFixed(2)} mm, from ${text(first)} to ${text(second)}` : `From ${text(first)}: click the second point.`;
});

/** Takes a measuring point under the pointer. */
function pick(event: MouseEvent): void {
    const point = props.scene.pick_point(event.clientX, event.clientY);
    if (point) points.value = points.value.length >= 2 ? [point] : [...points.value, point];
}

/** Removes the camera outlines. */
function clear_cameras(): void {
    for (const lines of drawn.splice(0)) {
        lines.removeFromParent();
        lines.geometry.dispose();
    }
}

watch(is_measuring, (on, _, cleanup) => {
    points.value = [];
    if (!on) return;
    const canvas = props.scene.canvas;
    canvas.addEventListener('click', pick);
    cleanup(() => canvas.removeEventListener('click', pick));
});
watch([axis, offset], () => props.scene.set_section(axis.value === null ? null : { axis: axis.value, offset_mm: Number(offset.value) || 0 }));
watch([show_cameras, cameras], () => {
    clear_cameras();
    for (const camera of show_cameras.value ? cameras.value : []) {
        const segments = frustum_segments(camera);
        if (segments) drawn.push(frustum_lines(segments));
    }
    for (const lines of drawn) props.scene.machine_root.add(lines);
    props.scene.invalidate();
});
watch(show_grid, shown => props.scene.set_grid_shown(shown));
watch([show_travel, show_origin, travel], () => {
    clear_overlays();
    overlays = [
        ...(show_travel.value && travel.value ? [travel_lines(travel.value)] : []),
        ...(show_origin.value ? [origin_axes()] : []),
    ];
    for (const item of overlays) props.scene.machine_root.add(item);
    props.scene.invalidate();
});
watch([is_following, () => props.tool_mm], () => {
    if (is_following.value && props.tool_mm) props.scene.look_at_machine_point(props.tool_mm);
});
onBeforeUnmount(() => {
    clear_cameras();
    clear_overlays();
});
</script>

<style scoped>
.view-tools { position: absolute; left: .5rem; top: 3rem; z-index: 2; padding: .35rem .5rem; border-radius: .25rem; background: #222830; color: #dce5ef; font-size: .8rem; max-width: 20rem; }
.view-tools summary { cursor: pointer; }
fieldset { border: 0; padding: 0; margin: .3rem 0 0; }
.view-tools label { display: block; margin-top: .3rem; }
.view-tools__row { display: flex; gap: .4rem; flex-wrap: wrap; margin-top: .3rem; }
.view-tools input[type='number'] { width: 5rem; }
</style>
