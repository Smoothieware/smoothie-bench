<template>
  <figure class="heat" data-testid="temperature-graph">
    <svg viewBox="0 0 240 80" role="img" aria-label="Temperature history">
      <polyline v-for="line in lines" :key="`t-${line.name}`" :points="line.target" class="heat__target" />
      <polyline v-for="line in lines" :key="`c-${line.name}`" :points="line.current" class="heat__current" :data-name="line.name" />
    </svg>
    <figcaption>{{ caption }}</figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { HeatHistory } from '../../workshop/temperature_history';

/** The recent temperatures of each controller: solid is measured, dashed is the target. */
const props = defineProps<{ history: HeatHistory }>();
const WIDTH = 240;
const HEIGHT = 80;
const all = computed(() => Object.values(props.history).flat());
const top = computed(() => Math.max(50, ...all.value.flatMap(sample => [sample.current_c, sample.target_c])));
const first = computed(() => Math.min(...all.value.map(sample => sample.at_s), 0));
const span = computed(() => Math.max(10, Math.max(...all.value.map(sample => sample.at_s), 0) - first.value));
const lines = computed(() => Object.entries(props.history).map(([name, samples]) => {
    const at = (sample: { at_s: number }, value: number): string => `${(((sample.at_s - first.value) / span.value) * WIDTH).toFixed(1)},${(HEIGHT - (value / top.value) * HEIGHT).toFixed(1)}`;
    return { name, current: samples.map(sample => at(sample, sample.current_c)).join(' '), target: samples.map(sample => at(sample, sample.target_c)).join(' ') };
}));
const caption = computed(() => Object.entries(props.history).map(([name, samples]) => {
    const last = samples[samples.length - 1];
    return last === undefined ? name : `${name} ${last.current_c.toFixed(1)} of ${last.target_c.toFixed(0)} °C`;
}).join(', ') + `. Scale 0 to ${Math.round(top.value)} °C.`);
</script>

<style scoped>
.heat { margin: 0; }
.heat svg { width: 100%; height: 5rem; background: rgb(0 0 0 / 35%); border-radius: 0.3rem; }
.heat polyline { fill: none; stroke-width: 1.5px; vector-effect: non-scaling-stroke; }
.heat__current { stroke: #ff8a65; }
.heat__target { stroke: #ff8a65; stroke-dasharray: 3 3; opacity: 0.6; }
.heat figcaption { font-size: 0.8rem; opacity: 0.8; }
</style>
