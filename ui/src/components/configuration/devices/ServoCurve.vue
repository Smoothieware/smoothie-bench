<template>
  <fieldset class="servo-curve" :disabled="is_read_only" :data-field-path="`${entry.path}/angle_at_duty`">
    <legend>Angle for each PWM duty</legend>
    <div v-for="(point, index) in points" :key="index" class="servo-curve__row">
      <UnitInput :model_value="point[0]" :min="0" :max="1" unit="duty" :label="`Duty of point ${index + 1}`" @commit="(value: number | null) => change(index, 0, value)" />
      <UnitInput :model_value="point[1]" unit="°" :label="`Angle of point ${index + 1}`" @commit="(value: number | null) => change(index, 1, value)" />
      <Button size="small" text severity="danger" :aria-label="`Remove point ${index + 1}`" :disabled="is_read_only" @click="store(points.filter((_, at) => at !== index))"><IconTrash :size="16" /></Button>
    </div>
    <Button size="small" text :disabled="is_read_only" @click="store([...points, [1, 180]])"><IconPlus :size="16" /> Add point</Button>
  </fieldset>
</template>

<script setup lang="ts">
// External
import { IconPlus, IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import { computed, inject, ref } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import UnitInput from '../fields/UnitInput.vue';
import type { DeviceEntry } from './device_patches';

/** The table that turns a servo's duty into its angle. */
const props = defineProps<{ entry: DeviceEntry }>();
const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const points = computed(() => props.entry.value.angle_at_duty as [number, number][]);

/** Commits the whole table. */
function store(next: [number, number][]): void {
    editor.edit([{ op: 'set', path: `${props.entry.path}/angle_at_duty`, value: next }]);
}

/** Changes one number of one point. */
function change(index: number, which: 0 | 1, value: number | null): void {
    if (value === null) return;
    store(points.value.map((point, at): [number, number] => at !== index ? point : which === 0 ? [value, point[1]] : [point[0], value]));
}
</script>

<style scoped>
.servo-curve { border: 1px solid var(--p-content-border-color); border-radius: 6px; }
.servo-curve__row { display: flex; flex-wrap: wrap; gap: 0.5rem; margin-bottom: 0.35rem; }
</style>
