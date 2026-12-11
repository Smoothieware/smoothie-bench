<template>
  <svg class="travel-diagram" viewBox="0 0 260 46" role="img" :aria-label="summary">
    <line x1="20" y1="22" x2="240" y2="22" class="travel" />
    <g v-for="mark in marks" :key="mark.id">
      <path :d="`M ${mark.x} 22 l -5 -10 h 10 z`" class="endstop" />
      <text :x="mark.x" y="9" text-anchor="middle">{{ mark.id }}</text>
    </g>
    <circle :cx="at(axis.home_position)" cy="22" r="4" class="home" />
    <text x="20" y="40">{{ axis.min }}</text>
    <text x="240" y="40" text-anchor="end">{{ axis.max }}</text>
  </svg>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';
import type { AxisDefinition, EndstopDefinition } from '@shared-types/generated';

/** The travel of one axis with its endstops (triangles) and home position (dot). */
const props = defineProps<{ axis: AxisDefinition; endstops: readonly EndstopDefinition[] }>();

/** Horizontal place of a position, kept inside the drawing. */
function at(position: number): number {
    const share = (position - props.axis.min) / ((props.axis.max - props.axis.min) || 1);
    return 20 + 220 * Math.min(1, Math.max(0, share));
}

const marks = computed(() => props.endstops.map(item => ({ id: item.endstop_id, x: at(item.trigger_position) })));
const summary = computed(() => `Travel ${props.axis.min} to ${props.axis.max}, home at ${props.axis.home_position}, ${props.endstops.length} endstops.`);
</script>

<style scoped>
.travel-diagram { width: 100%; max-width: 26rem; }
.travel-diagram .travel { stroke: var(--p-text-muted-color); stroke-width: 2; }
.travel-diagram .endstop { fill: var(--p-orange-400); }
.travel-diagram .home { fill: var(--p-primary-color); }
.travel-diagram text { fill: var(--p-text-muted-color); font-size: 9px; }
</style>
