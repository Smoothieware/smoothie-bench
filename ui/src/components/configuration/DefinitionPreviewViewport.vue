<template>
  <aside class="preview" aria-label="Machine preview">
    <div class="preview__view">
      <MachineCanvas
        :definition="shown" :joint_kinds="joint_kinds" :joint_values="joint_values" :sim_time_us="moved_ms * 1000"
        :received_ms="moved_ms" :playback_speed="1" :workpiece="null" :workpiece_origin_mm="[0, 0, 0]"
        :workpiece_revision="0" :take_workpiece_updates="no_updates" :ghost_stock="ghost_stock"
      />
    </div>
    <p class="preview__note"><IconInfoCircle :size="14" /> Preview only, does not move the machine.</p>
    <label v-for="slider in sliders" :key="slider.joint_id" class="preview__jog">
      <span>{{ slider.joint_id }}</span>
      <Slider
        :model-value="slider.value" :min="slider.min" :max="slider.max" :step="0.5" :aria-label="`Preview ${slider.joint_id}`"
        @update:model-value="(value: number | number[]) => jog(slider.joint_id, value)"
      />
      <output>{{ slider.value.toFixed(1) }}</output>
    </label>
  </aside>
</template>

<script setup lang="ts">
// External
import { IconInfoCircle } from '@tabler/icons-vue';
import Slider from 'primevue/slider';
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { stock_box } from '../../format/stock_form';
import { use_definition_editor_store } from '../../stores/definition_editor';
import { use_workpiece_store } from '../../stores/workpiece';
import type { ColumnUpdates } from '../../three/WorkpieceView';
import MachineCanvas from '../MachineCanvas.vue';
import { PREVIEW_DELAY_MS, preview_sliders } from './preview_joints';

const editor = use_definition_editor_store();
/** The definition the view was last built from. */
const shown = shallowRef<MachineDefinition | null>(editor.definition);
const positions = ref<Record<string, number>>({});
const moved_ms = ref(0);
let timer: ReturnType<typeof setTimeout> | null = null;

const workpiece = use_workpiece_store();
const ghost_stock = computed(() => (workpiece.edited_stock === null ? null : stock_box(workpiece.edited_stock)));
const sliders = computed(() => preview_sliders(shown.value, positions.value));
const joint_kinds = computed(() => (shown.value?.tree.joints ?? []).map(joint => joint.kind));
const joint_values = computed(() => (shown.value?.tree.joints ?? [])
    .map(joint => sliders.value.find(item => item.joint_id === joint.joint_id)?.value ?? 0));

/** The preview has no workpiece. */
function no_updates(): ColumnUpdates {
    return { is_cleared: false, columns: new Map() };
}

/** Moves one joint of the picture. */
function jog(joint_id: string, value: number | number[]): void {
    positions.value = { ...positions.value, [joint_id]: Array.isArray(value) ? value[0] ?? 0 : value };
    moved_ms.value = performance.now();
}

// Side effect only: rebuild the 3D objects once the edits pause (a new machine shows at once).
watch(() => editor.definition, next => {
    if (timer !== null) clearTimeout(timer);
    if (next === null || shown.value === null || next.machine_id !== shown.value.machine_id) {
        shown.value = next;
        positions.value = {};
        return;
    }
    timer = setTimeout(() => { shown.value = next; }, PREVIEW_DELAY_MS);
});
onBeforeUnmount(() => {
    if (timer !== null) clearTimeout(timer);
});
</script>

<style scoped>
.preview { display: flex; flex-direction: column; gap: 0.5rem; }
.preview__view { height: 20rem; min-width: 0; overflow: hidden; }
.preview__note { display: flex; align-items: center; gap: 0.3rem; margin: 0; font-size: 0.8rem; color: var(--p-text-muted-color); }
.preview__jog { display: grid; grid-template-columns: minmax(0, 6rem) minmax(0, 1fr) 4rem; align-items: center; gap: 0.75rem; font-size: 0.85rem; }
</style>
