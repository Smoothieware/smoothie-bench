<template>
  <figure class="arrangement-diagram">
    <svg viewBox="0 0 240 150" role="img" :aria-label="`Schematic of the ${kind.replace('_', '-')} layout`">
      <rect x="10" y="132" width="220" height="10" class="frame" />
      <rect x="196" y="14" width="10" height="118" class="frame" />
      <rect x="108" y="14" width="98" height="10" class="frame" />
      <rect x="108" y="24" width="24" height="34" class="body" />
      <rect x="116" y="58" width="8" height="26" class="tool" />
      <rect x="75" y="112" width="90" height="10" class="body" />
      <g v-for="(mark, index) in marks" :key="index">
        <circle :cx="mark.x" :cy="mark.y" r="9" class="pivot" />
        <text :x="mark.x" :y="mark.y + 4" text-anchor="middle">{{ (axes[index] ?? '').toUpperCase() }}</text>
      </g>
    </svg>
    <figcaption>Schematic, not to scale: where the two rotary axes sit.</figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import type { ArrangementKind } from './five_axis';

/** Where the rotary axes of a layout sit. */
const props = defineProps<{ kind: ArrangementKind; axes: readonly string[] }>();

const PLACES: Record<ArrangementKind, { x: number; y: number }[]> = {
    table_table: [{ x: 62, y: 117 }, { x: 120, y: 126 }],
    head_head: [{ x: 120, y: 30 }, { x: 120, y: 54 }],
    head_table: [{ x: 120, y: 42 }, { x: 120, y: 126 }],
};
const marks = computed(() => PLACES[props.kind]);
</script>

<style scoped>
.arrangement-diagram { margin: 0.5rem 0; max-width: 18rem; }
.arrangement-diagram .frame { fill: var(--p-surface-600); }
.arrangement-diagram .body { fill: var(--p-surface-400); }
.arrangement-diagram .tool { fill: var(--p-orange-400); }
.arrangement-diagram .pivot { fill: var(--p-primary-color); }
.arrangement-diagram text { fill: var(--p-primary-contrast-color); font-size: 11px; }
.arrangement-diagram figcaption { font-size: 0.8rem; color: var(--p-text-muted-color); }
</style>
