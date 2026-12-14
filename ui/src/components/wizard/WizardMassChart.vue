<template>
  <figure v-if="parts.length > 0" class="mass-chart">
    <figcaption>{{ chart.label }}</figcaption>
    <ul :aria-label="chart.label">
      <li v-for="part in parts" :key="part.name">
        <span class="mass-chart__name">{{ part.name }}</span>
        <span class="mass-chart__bar" role="img" :aria-label="`${part.name}: ${part.text}`">
          <span :style="{ width: `${part.percent}%` }" />
        </span>
        <span class="mass-chart__value">{{ part.text }}</span>
      </li>
    </ul>
    <p class="mass-chart__source">{{ chart.source }}</p>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { DesignChart } from '@shared-types/generated';

const props = defineProps<{ chart: DesignChart }>();
const parts = computed(() => {
    const largest = Math.max(0, ...props.chart.series.map(([, kg]) => kg));
    return props.chart.series.map(([, kg], index) => ({
        name: props.chart.point_labels[index] ?? `Part ${index + 1}`,
        text: `${Number(kg.toPrecision(3))} ${props.chart.y_unit}`,
        percent: largest > 0 ? Math.max(2, 100 * kg / largest) : 0,
    }));
});
</script>

<style scoped>
.mass-chart { margin: .55rem 0 0; }
.mass-chart figcaption { font-size: .92rem; font-weight: 650; }
.mass-chart ul { list-style: none; margin: .3rem 0; padding: 0; display: grid; gap: .25rem; }
.mass-chart li { display: grid; grid-template-columns: minmax(8rem, 1fr) 2fr auto; gap: .5rem; align-items: center; font-size: .83rem; }
.mass-chart__bar { display: block; height: .6rem; background: var(--p-content-border-color); border-radius: .3rem; overflow: hidden; }
.mass-chart__bar > span { display: block; height: 100%; background: var(--p-primary-color); }
.mass-chart__source { margin: 0; font-size: .83rem; color: var(--p-text-muted-color); }
</style>
