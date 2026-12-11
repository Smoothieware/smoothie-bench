<template>
  <figure class="spindle-curve">
    <svg viewBox="-2 -2 244 84" role="img" :aria-label="summary" preserveAspectRatio="none">
      <polyline points="0,0 0,80 240,80" class="spindle-curve__axis" />
      <polyline :points="curve.points" class="spindle-curve__line" />
    </svg>
    <figcaption>{{ summary }}</figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { curve_points, rpm_for_duty } from './spindle_curve';
import type { SpindleCurveSettings } from './spindle_curve';

/** Commanded speed against PWM duty of a PWM-driven spindle. */
const props = defineProps<{ settings: SpindleCurveSettings }>();

const curve = computed(() => curve_points(props.settings, 240, 80));
const summary = computed(() => `Speed against duty from 0 to 100 %: stopped below ${Math.round(props.settings.min_duty * 100)} %, `
    + `${Math.round(rpm_for_duty(props.settings, 1))} rpm at full duty.`);
</script>

<style scoped>
.spindle-curve { margin: 0; display: grid; gap: 0.25rem; max-width: 20rem; }
.spindle-curve svg { width: 100%; height: 6rem; }
.spindle-curve polyline { fill: none; vector-effect: non-scaling-stroke; }
.spindle-curve__axis { stroke: var(--p-content-border-color); }
.spindle-curve__line { stroke: var(--p-primary-color); stroke-width: 2; }
.spindle-curve figcaption { font-size: 0.75rem; color: var(--p-text-muted-color); }
</style>
