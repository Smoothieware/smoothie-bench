<template>
  <figure v-if="plot !== null" class="guided-chart">
    <figcaption>{{ chart.label }}</figcaption>
    <svg viewBox="0 0 310 168" role="img" :aria-label="summary">
      <path d="M56 14v116h238" class="guided-chart__axis" />
      <line :x1="plot.current.x" :x2="plot.current.x" y1="14" y2="130" class="guided-chart__current" />
      <polyline :points="plot.points" class="guided-chart__curve" />
      <circle v-for="sample in plot.samples" :key="sample.span" :cx="sample.x" :cy="sample.y" r="5" class="guided-chart__sample">
        <title>{{ sample.span.toFixed(1) }} {{ chart.x_unit }}, {{ sample.value.toPrecision(4) }} {{ chart.y_unit }}</title>
      </circle>
      <circle :cx="plot.current.x" :cy="plot.current.y" r="4" class="guided-chart__mark">
        <title>{{ summary }}</title>
      </circle>
      <text x="52" y="18" text-anchor="end">{{ Number(plot.y_max.toPrecision(3)) }}</text>
      <text x="52" y="132" text-anchor="end">0</text>
      <text x="56" y="143">{{ plot.x_min.toFixed(0) }}</text>
      <text x="294" y="143" text-anchor="end">{{ plot.x_max.toFixed(0) }}</text>
      <text x="175" y="161" text-anchor="middle">{{ x_label }} ({{ chart.x_unit }})</text>
      <text x="13" y="74" text-anchor="middle" transform="rotate(-90 13 74)">{{ y_label }} ({{ chart.y_unit }})</text>
    </svg>
    <p>{{ summary }}</p>
    <p class="guided-chart__source">{{ chart.source }}</p>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { DesignChart } from '@shared-types/generated';

const props = defineProps<{ chart: DesignChart; current_x: number; x_label: string; y_label: string }>();
const plot = computed(() => {
    const series = props.chart.series;
    if (series.length < 2) return null;
    const x_min = Math.min(...series.map(([x]) => x));
    const x_max = Math.max(...series.map(([x]) => x));
    const y_max = Math.max(...series.map(([, y]) => y));
    if (x_max <= x_min || y_max <= 0) return null;

    const current_sample = series.reduce((nearest, sample) =>
        Math.abs(sample[0] - props.current_x) < Math.abs(nearest[0] - props.current_x) ? sample : nearest);
    const points = series.map(([span, value]) => ({
        x: 56 + 238 * (span - x_min) / (x_max - x_min),
        y: 130 - 116 * value / y_max,
        span,
        value,
    }));
    const current = points.find(sample => sample.span === current_sample[0]);
    if (current === undefined) return null;
    return { x_min, x_max, y_max, current, samples: points, points: points.map(({ x, y }) => `${x},${y}`).join(' ') };
});

const summary = computed(() => {
    const sample = plot.value?.current;
    return sample === undefined ? props.chart.label
        : `At ${props.x_label.toLowerCase()} ${sample.span.toFixed(0)} ${props.chart.x_unit}, the ${props.y_label.toLowerCase()} is ${Number(sample.value.toPrecision(4))} ${props.chart.y_unit}.`;
});
</script>

<style scoped>
.guided-chart { margin: .55rem 0 0; }
.guided-chart figcaption { font-size: .92rem; font-weight: 650; }
.guided-chart svg { width: 100%; max-height: 12rem; }
.guided-chart text { fill: var(--p-text-muted-color); font-size: 10px; }
.guided-chart__axis { fill: none; stroke: var(--p-content-border-color); }
.guided-chart__current, .guided-chart__curve { fill: none; stroke: var(--p-primary-color); }
.guided-chart__current { stroke-dasharray: 4 3; }
.guided-chart__curve { stroke-width: 2; }
.guided-chart__mark { fill: var(--p-primary-color); }
.guided-chart__sample { fill: transparent; }
.guided-chart__sample:hover { fill: var(--p-primary-color); }
.guided-chart p { margin: 0; font-size: .83rem; }
.guided-chart__source { color: var(--p-text-muted-color); }
</style>
