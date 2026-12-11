<template>
  <svg class="tool-drawing" role="img" :aria-label="summary" :viewBox="`${-box.half} ${-box.text} ${box.half * 2} ${box.top + box.text * 3.5}`">
    <polygon :points="tool_outline(tool)" />
    <g class="tool-drawing__dimensions" :font-size="box.text">
      <path :d="`M ${-box.radius} ${box.top + box.text * 0.6} H ${box.radius} M ${box.side} 0 V ${box.top}`" />
      <text :x="0" :y="box.top + box.text * 1.8" text-anchor="middle">&#8960; {{ tool.diameter_mm }} mm</text>
      <text :transform="`translate(${box.side + box.text * 1.2} ${box.top / 2}) rotate(-90)`" text-anchor="middle">{{ tool.length_mm }} mm</text>
    </g>
  </svg>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';
import type { ToolDefinition } from '@shared-types/generated';

// Ours
import { tool_outline } from './library_forms';

/** Side view of a tool with its diameter and length. */
const props = defineProps<{ tool: ToolDefinition }>();

/** Sizes of the drawing, in the tool's millimetres. */
const box = computed(() => {
    const radius = Math.max(props.tool.diameter_mm, 1) / 2;
    const top = Math.max(props.tool.length_mm, radius);
    const text = Math.max(top, radius * 2) * 0.07;
    return { radius, top, text, side: radius + text * 0.6, half: radius + text * 3 };
});
const summary = computed(() => `Side view of ${props.tool.id || 'the new tool'}: diameter ${props.tool.diameter_mm} mm, length ${props.tool.length_mm} mm`);
</script>

<style scoped>
.tool-drawing { height: 14rem; width: 12rem; fill: var(--p-primary-color); }
.tool-drawing__dimensions path { stroke: var(--p-text-muted-color); stroke-width: 1; vector-effect: non-scaling-stroke; fill: none; }
.tool-drawing__dimensions text { fill: var(--p-text-color); }
</style>
