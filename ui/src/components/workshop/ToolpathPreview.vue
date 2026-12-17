<template>
  <figure class="preview" data-testid="toolpath-preview">
    <div v-if="preview.moves.length" class="preview__views" role="group" aria-label="View direction">
      <button v-for="code in planes" :key="code" type="button" :aria-pressed="plane === code" @click="plane = code">{{ views[code] }}</button>
      <label><input v-model="rapids" type="checkbox" :disabled="preview.extent === null" /> Show rapids</label>
    </div>
    <svg :viewBox="bounds.view_box" role="img" :aria-label="`${views[plane]} view of ${name}. Click a move to inspect its line.`" preserveAspectRatio="xMidYMid meet" @click="pick">
      <g transform="scale(1 -1)">
        <polyline v-for="(path, index) in drawing" v-show="rapids || !path.rapid" :key="index" :points="path.points" :class="path.rapid ? 'preview__rapid' : 'preview__cut'" />
        <template v-if="selected && (rapids || !selected.rapid)">
          <polyline class="preview__selected" :points="selected.points" />
          <circle :cx="selected.marker[0]" :cy="selected.marker[1]" :r="bounds.marker" fill="#74f6d5" />
        </template>
      </g>
    </svg>
    <div v-if="selected" class="preview__inspect">
      <label>Move {{ cursor + 1 }} / {{ preview.moves.length }}
        <input v-model.number="cursor" type="range" min="0" :max="preview.moves.length - 1" step="1" data-testid="preview-move" />
      </label>
      <button type="button" aria-label="Previous move" :disabled="cursor === 0" @click="cursor--">Previous</button>
      <button type="button" aria-label="Next move" :disabled="cursor >= preview.moves.length - 1" @click="cursor++">Next</button>
      <output>{{ selected.rapid ? (rapids ? 'Rapid' : 'Rapid (hidden)') : 'Work' }} → X {{ selected.x.toFixed(3) }} Y {{ selected.y.toFixed(3) }} Z {{ selected.z.toFixed(3) }} mm · length {{ selected.distance.toFixed(2) }} mm</output>
      <code>Line {{ selected.line }} · {{ selected.source }}</code>
      <button v-if="can_locate" type="button" @click="emit('locate', selected.line)">Select in editor</button>
    </div>
    <figcaption data-testid="toolpath-caption">
      <template v-if="preview.extent === null">{{ name }} has no working moves to draw.</template>
      <template v-else>{{ name }} · {{ views[plane] }}. Work limits X {{ range(0) }}, Y {{ range(1) }}, Z {{ range(2) }} mm. Solid lines work, dashed lines are rapids.</template>
      <span v-if="preview.moves.length"> Drawn travel {{ preview.work_mm.toFixed(1) }} mm working, {{ preview.rapid_mm.toFixed(1) }} mm rapid.</span>
      <template v-if="preview.skipped > 0"> Skipped {{ preview.skipped }} (lines {{ preview.omitted_lines.join(', ') }}{{ preview.skipped > preview.omitted_lines.length ? '…' : '' }}).</template>
      <template v-if="preview.first_problem">
        {{ preview.first_problem }} on line {{ preview.omitted_lines[0] }}. Later positions may be approximate.
        <button v-if="can_locate" type="button" @click="emit('locate', preview.omitted_lines[0])">Select skipped line</button>
      </template>
      <strong v-if="preview.truncated">Drawing stopped at {{ preview.moves.length }} moves.</strong>
      Click a segment to inspect it. File coordinates start at zero and ignore work offsets.
    </figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed, ref, watch } from 'vue';

// Ours
import { pick_move, program_bounds, project_program } from '../../workshop/toolpath_projection';
import type { Projection } from '../../workshop/toolpath_projection';
import { preview_of } from '../../workshop/gcode_preview';

/** A drawing of a program before it is played. */
const props = defineProps<{ name: string; text: string; can_locate?: boolean }>();
const emit = defineEmits<{ locate: [line: number] }>();
const planes: Projection[] = ['XY', 'XZ', 'YZ'];
const views: Record<Projection, string> = { XY: 'Top XY', XZ: 'Front XZ', YZ: 'Side YZ' };
const plane = ref<Projection>('XY');
const cursor = ref(0);
const rapids = ref(true);
watch(() => props.text, () => { cursor.value = 0; rapids.value = true; });
const lines = computed(() => props.text.split(/\r\n?|\n/));
const preview = computed(() => preview_of(props.text));
// Keep path formatting out of the range input's render loop.
const paths = computed(() => project_program(preview.value, plane.value));
const drawing = computed(() => paths.value.map(path => ({
    rapid: path.is_rapid, points: path.points.map(point => point.join(',')).join(' '),
})));
const selected = computed(() => {
    const move = preview.value.moves[cursor.value];
    if (!move) return null;
    const path = paths.value[move.path];
    const end = preview.value.paths[move.path]?.points[move.last];
    const marker = path?.points[move.last];
    if (!path || !end || !marker) return null;
    return {
        marker, rapid: path.is_rapid, x: end[0], y: end[1], z: end[2], distance: move.distance_mm,
        points: path.points.slice(move.first, move.last + 1).map(point => point.join(',')).join(' '),
        line: move.line, source: lines.value[move.line - 1],
    };
});
const bounds = computed(() => program_bounds(paths.value, rapids.value));

/** Map the pointer through the SVG transform, including the letterbox margins. */
function pick(event: MouseEvent): void {
    const svg = event.currentTarget as SVGSVGElement;
    const screen = svg.getScreenCTM();
    if (!screen || !screen.a || !screen.d) return;
    const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(screen.inverse());
    const index = pick_move({
        point: [point.x, -point.y], radius: 8 / Math.abs(screen.a), current: cursor.value,
        moves: preview.value.moves, paths: paths.value, rapids: rapids.value,
    });
    if (index !== null) cursor.value = index;
}

/** The extent of one axis in words. */
function range(axis: number): string {
    const extent = preview.value.extent;
    return extent === null ? '' : `${(extent.min[axis] ?? 0).toFixed(1)} to ${(extent.max[axis] ?? 0).toFixed(1)}`;
}
</script>

<style scoped>
.preview { margin: 0.4rem 0 0; }
.preview__views { display: flex; flex-wrap: wrap; align-items: center; gap: .35rem; margin-bottom: .4rem; }
.preview__views label { margin-left: auto; }
.preview button { border: 1px solid currentColor; border-radius: .3rem; padding: .3rem .55rem; background: transparent; color: inherit; cursor: pointer; }
.preview button:disabled { opacity: .5; cursor: default; }
.preview button[aria-pressed=true] { background: #74f6d5; color: #0c2123; }
.preview svg { cursor: crosshair; width: 100%; height: 14rem; background: rgb(0 0 0 / 35%); border-radius: 0.3rem; }
.preview polyline { fill: none; stroke-width: 1px; vector-effect: non-scaling-stroke; }
.preview__cut { stroke: #ffb74d; }
.preview__rapid { stroke: #64b5f6; stroke-dasharray: 4 3; }
.preview polyline.preview__selected { stroke: #74f6d5; stroke-width: 3px; }
.preview__inspect { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem 1rem; padding: 0.5rem 0; }
.preview__inspect label:first-child { flex: 1 1 14rem; display: flex; gap: 0.5rem; }
.preview__inspect input[type=range] { flex: 1; min-width: 4rem; accent-color: #74f6d5; }
.preview__inspect output, .preview__inspect code { font: 0.9rem monospace; overflow-wrap: anywhere; }
.preview__inspect output { flex-basis: 100%; color: #74f6d5; }
.preview figcaption { font-size: 0.8rem; opacity: 0.8; }
</style>
