<template>
  <div class="guided-height">
    <WizardNumber label="Spindle height offset (mm)" :value="value" :min="range?.[0]"
      :max="range?.[1]" :disabled="disabled" @input="emit('offset', $event)" />
    <label v-if="range && range[0] < range[1]">
      <span>Catalogue slide {{ range[0] }} to {{ range[1] }} mm</span>
      <input type="range" :value="value" :min="range[0]" :max="range[1]" step="0.1" :disabled="disabled" @change="slide">
    </label>
    <p>Zero is the catalogue mounting height. Positive offset raises the spindle relative to the plate.</p>
    <label class="guided-height__check">
      <input v-model="keep_height" type="checkbox" :disabled="disabled">
      Keep the current spindle offset when solving
    </label>
    <Button outlined label="Check tool heights" :disabled="disabled" @click="emit('solve', keep_height)" />
    <div v-if="proposal" aria-live="polite">
      <svg v-if="diagram.length" viewBox="0 0 310 144" role="img" aria-label="Tool work planes measured from the plate reference">
        <line x1="20" x2="290" :y1="datum" :y2="datum" class="guided-height__datum" />
        <text x="20" :y="datum - 4">Plate reference (0 mm)</text>
        <g v-for="plane in diagram" :key="plane.key">
          <rect v-if="plane.top < plane.bottom" x="20" width="270" :y="plane.top" :height="plane.bottom - plane.top" />
          <line x1="20" x2="290" :y1="plane.top" :y2="plane.top" />
          <line v-if="plane.top < plane.bottom" x1="20" x2="290" :y1="plane.bottom" :y2="plane.bottom" />
          <title>{{ plane.label }}</title>
        </g>
      </svg>
      <ul v-if="diagram.length">
        <li v-for="plane in diagram" :key="plane.key">{{ plane.label }}</li>
      </ul>
      <p v-for="conflict in proposal.conflicts" :key="conflict">{{ conflict }}</p>
      <p v-for="finding in proposal.findings" :key="finding.finding_id" role="status">{{ finding.message }}</p>
      <Button v-if="proposal.feasible" text label="Apply proposed heights"
        :disabled="disabled" @click="emit('apply')" />
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref } from 'vue';

// Ours
import type { DesignHeightProposal } from '@shared-types/generated';
import WizardNumber from '../WizardNumber.vue';

const props = defineProps<{
    value: number; range?: [number, number] | null; proposal: DesignHeightProposal | null; disabled: boolean;
}>();
const emit = defineEmits<{ offset: [value: number]; solve: [keep_height: boolean]; apply: [] }>();
const keep_height = ref(false);
const bounds = computed(() => {
    const heights = props.proposal?.planes.flatMap(plane => plane.range_mm) ?? [];
    return { top: Math.max(0, ...heights), bottom: Math.min(0, ...heights) };
});

/** Maps signed heights to the shared elevation ruler. */
function elevation(z_mm: number): number {
    const { top, bottom } = bounds.value;
    return 17 + 110 * (top - z_mm) / (top - bottom || 1);
}

const datum = computed(() => elevation(0));
const diagram = computed(() => (props.proposal?.planes ?? []).map(plane => {
    const [min, max] = plane.range_mm;
    const position = min === max ? min.toFixed(2) : `${min.toFixed(2)} to ${max.toFixed(2)}`;
    return { key: `${plane.tool_instance_id}:${plane.kind}`, top: elevation(max), bottom: elevation(min),
        label: `${plane.tool_instance_id} · ${plane.kind} plane at ${position} mm` };
}));

/** Applies a user-selected position from the catalogue slide. */
function slide(event: Event): void {
    if (event.target instanceof HTMLInputElement && Number.isFinite(event.target.valueAsNumber)) {
        emit('offset', event.target.valueAsNumber);
    }
}
</script>

<style scoped>
.guided-height { display: grid; gap: .55rem; }
.guided-height label { display: grid; gap: .32rem; }
.guided-height .guided-height__check { display: flex; align-items: center; gap: .35rem; }
.guided-height p, .guided-height ul { margin: 0; }
.guided-height svg { display: block; width: 100%; max-height: 10rem; margin-top: .5rem; }
.guided-height line { stroke: var(--p-primary-color); }
.guided-height .guided-height__datum { stroke: var(--p-text-muted-color); stroke-dasharray: 4 3; }
.guided-height rect { fill: var(--p-primary-color); fill-opacity: .18; }
.guided-height text { fill: var(--p-text-muted-color); font-size: 10px; }
</style>
