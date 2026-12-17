<template>
  <figure v-if="samples.length > 1" class="workspace-chart" data-testid="workspace-chart">
    <svg viewBox="0 0 260 160" role="img" :aria-label="summary">
      <path d="M 40 10 V 130 H 250" class="axis" />
      <polyline :points="points" class="curve" />
      <text x="36" y="16" text-anchor="end">{{ top.toFixed(0) }}</text>
      <text x="36" y="132" text-anchor="end">{{ bottom.toFixed(0) }}</text>
      <text x="250" y="144" text-anchor="end">{{ widest.toFixed(0) }} mm radius</text>
      <text x="12" y="74" text-anchor="middle" transform="rotate(-90 12 74)">Z, mm</text>
    </svg>
    <figcaption>{{ summary }}</figcaption>
  </figure>
</template>

<script setup lang="ts">
// External
import { computed, inject, onBeforeUnmount, shallowRef, watch } from 'vue';

// Ours
import type { WorkspaceSample } from '@shared-types/generated';
import { services_key } from '../../../services';
import { use_definition_editor_store } from '../../../stores/definition_editor';

/** The server's reachable radius of the delta being edited, against height. */
const services = inject(services_key);
const editor = use_definition_editor_store();
const samples = shallowRef<WorkspaceSample[]>([]);
let abort: AbortController | null = null;

const bottom = computed(() => samples.value[0]?.z_mm ?? 0);
const top = computed(() => samples.value.at(-1)?.z_mm ?? 0);
const widest = computed(() => Math.max(0, ...samples.value.map(item => item.radius_mm)));
const points = computed(() => samples.value.map(item => {
    const x = 40 + 210 * item.radius_mm / (widest.value || 1);
    const y = 130 - 120 * (item.z_mm - bottom.value) / ((top.value - bottom.value) || 1);
    return `${x},${y}`;
}).join(' '));
/** The chart in words, also its accessible name. */
const summary = computed(() => {
    const full = samples.value.filter(item => item.radius_mm >= widest.value - 0.05).at(-1);
    return `Reachable radius ${widest.value.toFixed(1)} mm up to Z ${(full?.z_mm ?? 0).toFixed(0)} mm, narrowing above.`;
});

// Side effect only: ask the server again when the geometry or the axes change.
watch(() => JSON.stringify([editor.definition?.kinematics, editor.definition?.axes]), async () => {
    abort?.abort();
    const current = editor.definition;
    if (!services || !current) return;
    const controller = new AbortController();
    abort = controller;
    const result = await services.definitions.workspace(current, controller.signal);
    // A reply that raced past its abort must not overwrite the newer chart.
    if (result.is_ok && !controller.signal.aborted) samples.value = result.value.samples;
}, { immediate: true });
onBeforeUnmount(() => abort?.abort());
</script>

<style scoped>
.workspace-chart { margin: 0.5rem 0; max-width: 22rem; }
.workspace-chart .axis { fill: none; stroke: var(--p-content-border-color); }
.workspace-chart .curve { fill: none; stroke: var(--p-primary-color); stroke-width: 2; }
.workspace-chart text { fill: var(--p-text-muted-color); font-size: 10px; }
.workspace-chart figcaption { font-size: 0.8rem; color: var(--p-text-muted-color); }
</style>
