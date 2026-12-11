<template>
  <aside class="guide-preview" aria-label="Machine preview">
    <h2>Machine preview</h2>
    <div class="guide-preview__surface">
      <MachineCanvas :definition="model" :joint_kinds="joint_kinds" :joint_values="joint_values"
        :sim_time_us="updated * 1000" :received_ms="updated" :playback_speed="1" :workpiece="null"
        :workpiece_origin_mm="[0, 0, 0]" :workpiece_revision="0" :take_workpiece_updates="no_updates" />
    </div>
    <p class="guide-preview__caption">
      <IconInfoCircle :size="14" /> Preview only
      <span v-if="stale" role="status"> · Updating</span>
    </p>
    <label v-for="slider in sliders" :key="slider.id" class="guide-preview__jog">
      <span>{{ slider.name }}</span>
      <input type="range" :aria-label="`Preview ${slider.name}`" :value="slider.current" :min="slider.min"
        :max="slider.max" step="0.5" @input="move(slider.id, $event)">
      <output>{{ slider.current.toFixed(1) }}</output>
    </label>
    <dl v-if="result?.capability" class="guide-preview__capability">
      <div><dt>Travel</dt><dd>{{ result.capability.travel_mm.map(length).join(' × ') }} mm</dd></div>
      <div><dt>Spindle mass</dt><dd>{{ measure(result.capability.spindle_mass_kg, 'kg') }}</dd></div>
      <div><dt>Gantry beam mass estimate</dt><dd>{{ measure(result.capability.gantry_beam_mass_kg, 'kg') }}</dd></div>
      <div><dt>Travel per command pulse</dt><dd>{{ result.capability.resolution_mm.map(value => value.toPrecision(3)).join(' / ') }} mm</dd></div>
    </dl>
  </aside>
</template>

<script setup lang="ts">
// External
import { IconInfoCircle } from '@tabler/icons-vue';
import { computed, ref } from 'vue';
import { Vector3 } from 'three';

// Ours
import type { DesignEvaluation } from '@shared-types/generated';
import type { ViewDefinition } from '../../three/MachineView';
import { delta_rods } from '../../three/delta_arms';
import type { ColumnUpdates } from '../../three/WorkpieceView';
import MachineCanvas from '../MachineCanvas.vue';

const props = defineProps<{ result: DesignEvaluation | null; stale: boolean }>();
const updated = ref(0);
const positions = ref<Record<string, number>>({});
const model = computed<ViewDefinition | null>(() => {
    if (props.result === null) return null;
    return props.result.definition_preview ?? { machine_id: 'wizard_preview', tree: props.result.kinematic_tree };
});
const joint_kinds = computed(() => model.value?.tree.joints.map(joint => joint.kind) ?? []);
const delta_geometry = computed(() => {
    const geometry = model.value?.kinematics;
    return geometry?.type === 'delta' || geometry?.type === 'rotary_delta' ? geometry : null;
});
const workspace_samples = computed(() => props.result?.charts.find(chart =>
    chart.id === 'delta_workspace_radius' || chart.id === 'rotary_delta_workspace_radius',
)?.series ?? []);
const delta_height = computed(() => {
    const samples = workspace_samples.value;
    const last = samples.at(-1)?.[0] ?? 0;
    return Math.max(0, Math.min(positions.value.joint_z ?? last / 2, last));
});
const delta_half_width = computed(() => {
    const samples = workspace_samples.value;
    const i = samples.findIndex(([z]) => z >= delta_height.value);
    if (i < 0) return 0;
    // The smaller endpoint is conservative for an entire segment of the nominal workspace.
    return Math.min(samples[i]?.[1] ?? 0, samples[Math.max(0, i - 1)]?.[1] ?? 0) / Math.SQRT2;
});
const sliders = computed(() => (model.value?.tree.joints ?? []).flatMap(joint => {
    if (joint.kind === 'fixed' || joint.limits === null || 'delta_carriage' in joint.value_source || 'rotary_delta_arm' in joint.value_source) return [];
    const horizontal = delta_geometry.value !== null && ['joint_x', 'joint_y'].includes(joint.joint_id);
    const vertical = delta_geometry.value !== null && joint.joint_id === 'joint_z';
    const [min, max] = horizontal ? [-delta_half_width.value, delta_half_width.value]
        : vertical ? [0, workspace_samples.value.at(-1)?.[0] ?? 0] : joint.limits;
    const target = vertical ? delta_height.value : positions.value[joint.joint_id] ?? 0;
    return [{ id: joint.joint_id, name: joint.joint_id.replace('joint_', '').toUpperCase(), min, max,
        current: Math.max(min, Math.min(target, max)) }];
}));
const joint_values = computed(() => {
    const values = new Map(sliders.value.map(slider => [slider.id, slider.current]));
    const geometry = delta_geometry.value;
    const rods = geometry === null ? [] : delta_rods(geometry, new Vector3(
        values.get('joint_x') ?? 0, values.get('joint_y') ?? 0, values.get('joint_z') ?? 0,
    ));
    return model.value?.tree.joints.map(joint => {
        if (geometry?.type === 'delta' && 'delta_carriage' in joint.value_source) {
            const tower = joint.value_source.delta_carriage.tower;
            return (rods[tower]?.from.z ?? 0) - (geometry.carriage_height_offset[tower] ?? 0);
        }
        if ('rotary_delta_arm' in joint.value_source) {
            const rod = rods[joint.value_source.rotary_delta_arm.arm * 2];
            if (rod === undefined) return 0;
            const displacement = rod.to.clone().sub(rod.from);
            return Math.atan2(-displacement.z, Math.hypot(displacement.x, displacement.y)) * 180 / Math.PI;
        }
        return values.get(joint.joint_id) ?? 0;
    }) ?? [];
});

/** Moves one preview slider without contacting the simulator. */
function move(joint_id: string, event: Event): void {
    if (!(event.target instanceof HTMLInputElement)) return;
    positions.value = { ...positions.value, [joint_id]: event.target.valueAsNumber };
    updated.value = performance.now();
}

/** The schematic preview does not load workpiece geometry. */
function no_updates(): ColumnUpdates {
    return { is_cleared: false, columns: new Map() };
}

/** Formats a dimension. */
function length(value: number): string {
    return Number(value.toFixed(1)).toString();
}

/** Shows a measurement only when the catalogue supplies an estimate. */
function measure(value: number | null, unit: string): string {
    return value === null ? 'Estimate unavailable' : `${length(value)} ${unit}`;
}
</script>

<style scoped>
.guide-preview { display: flex; flex-direction: column; min-width: 0; gap: .65rem; }
.guide-preview h2 { font-size: 1rem; margin: 0; }
.guide-preview__surface { height: clamp(16rem, 38vh, 29rem); min-width: 0; overflow: hidden; border: 1px solid var(--p-content-border-color); border-radius: .65rem; }
.guide-preview__caption { display: flex; align-items: center; gap: .3rem; margin: 0; color: var(--p-text-muted-color); font-size: .82rem; }
.guide-preview__jog { display: grid; grid-template-columns: 1rem minmax(0, 1fr) 4rem; align-items: center; gap: .5rem; font-size: .86rem; }
.guide-preview__jog input { accent-color: var(--p-primary-color); width: 100%; }
.guide-preview__jog output { text-align: right; font-variant-numeric: tabular-nums; }
.guide-preview__capability { display: grid; gap: .4rem; margin: .25rem 0 0; }
.guide-preview__capability div { display: flex; justify-content: space-between; gap: .5rem; padding-bottom: .35rem; border-bottom: 1px solid var(--p-content-border-color); font-size: .85rem; }
.guide-preview__capability dt { color: var(--p-text-muted-color); }
.guide-preview__capability dd { text-align: right; margin: 0; font-variant-numeric: tabular-nums; }
</style>
