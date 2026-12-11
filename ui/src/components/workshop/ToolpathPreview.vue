<template>
  <figure class="preview" data-testid="toolpath-preview">
    <svg :viewBox="view_box" role="img" :aria-label="`Top view of ${name}`" preserveAspectRatio="xMidYMid meet">
      <g transform="scale(1 -1)">
        <polyline v-for="(path, index) in preview.paths" :key="index" :points="path.points.map(point => point.join(',')).join(' ')" :class="path.is_rapid ? 'preview__rapid' : 'preview__cut'" />
      </g>
    </svg>
    <figcaption data-testid="toolpath-caption">
      <template v-if="preview.extent === null">{{ name }} has no working moves to draw.</template>
      <template v-else>{{ name }}, seen from above: X {{ range(0) }}, Y {{ range(1) }}, Z {{ range(2) }} mm. Solid lines work, dashed lines are rapids.</template>
      <template v-if="preview.skipped > 0"> {{ preview.skipped }} lines are not drawn.</template>
      A drawing of the file's coordinates, not a simulation.
    </figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { preview_of } from '../../workshop/gcode_preview';

/** A drawing of a program before it is played. */
const props = defineProps<{ name: string; text: string }>();
const preview = computed(() => preview_of(props.text));
const view_box = computed(() => {
    const points = preview.value.paths.flatMap(path => path.points);
    if (points.length === 0) return '0 0 1 1';
    let [left, right, low, high] = [Infinity, -Infinity, Infinity, -Infinity];
    for (const [x, y] of points) { left = Math.min(left, x); right = Math.max(right, x); low = Math.min(low, y); high = Math.max(high, y); }
    const margin = Math.max(right - left, high - low, 1) * 0.05;
    return `${left - margin} ${-high - margin} ${right - left + 2 * margin} ${high - low + 2 * margin}`;
});

/** The extent of one axis in words. */
function range(axis: number): string {
    const extent = preview.value.extent;
    return extent === null ? '' : `${(extent.min[axis] ?? 0).toFixed(1)} to ${(extent.max[axis] ?? 0).toFixed(1)}`;
}
</script>

<style scoped>
.preview { margin: 0.4rem 0 0; }
.preview svg { width: 100%; height: 14rem; background: rgb(0 0 0 / 35%); border-radius: 0.3rem; }
.preview polyline { fill: none; stroke-width: 1px; vector-effect: non-scaling-stroke; }
.preview__cut { stroke: #ffb74d; }
.preview__rapid { stroke: #64b5f6; stroke-dasharray: 4 3; }
.preview figcaption { font-size: 0.8rem; opacity: 0.8; }
</style>
