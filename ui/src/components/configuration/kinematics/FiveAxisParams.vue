<template>
  <div v-if="five" class="five-axis">
    <FieldRow v-slot="slot" label="Layout" path="/kinematics/arrangement">
      <EnumSelect
        :id="slot.id" :model_value="layout.kind" :options="ARRANGEMENT_LABELS" :disabled="slot.is_disabled"
        @commit="(value: string | null) => set_arrangement(value as ArrangementKind, layout.axes)"
      />
    </FieldRow>
    <FieldRow
      v-for="([member, label], index) in ARRANGEMENT_AXES[layout.kind]" :key="member" v-slot="slot" :label="label"
      :path="`/kinematics/arrangement/${layout.kind}/${member}`"
    >
      <EnumSelect
        :id="slot.id" :model_value="layout.axes[index] ?? null" :options="rotary_options" :disabled="slot.is_disabled"
        @commit="(value: string | null) => set_axis(index, value)"
      />
    </FieldRow>
    <FieldRow v-slot="slot" label="Pivot offset" path="/kinematics/pivot_offset" help="From the first rotary axis to the second.">
      <VectorInput
        :model_value="five.pivot_offset" label="Pivot offset" unit="mm" :disabled="slot.is_disabled"
        @commit="(value: number[]) => editor.edit([{ op: 'set', path: '/kinematics/pivot_offset', value }])"
      />
    </FieldRow>
    <p class="five-axis__limits">Rotary travel limits are set on the axes, in the <router-link to="/configuration/axes">Axes section</router-link>.</p>
    <ArrangementDiagram :kind="layout.kind" :axes="layout.axes" />
  </div>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import EnumSelect from '../fields/EnumSelect.vue';
import FieldRow from '../fields/FieldRow.vue';
import VectorInput from '../fields/VectorInput.vue';
import ArrangementDiagram from './ArrangementDiagram.vue';
import { ARRANGEMENT_AXES, ARRANGEMENT_LABELS, make_arrangement, read_arrangement } from './five_axis';
import type { ArrangementKind } from './five_axis';

/** Layout, rotary axes and pivot of a five-axis machine. */
const editor = use_definition_editor_store();
const five = computed(() => editor.definition?.kinematics.type === 'five_axis' ? editor.definition.kinematics : null);
const layout = computed(() => five.value ? read_arrangement(five.value.arrangement) : { kind: 'table_table' as const, axes: ['a', 'c'] as [string, string] });
/** Rotary axes of the machine, and whatever is stored so it stays visible. */
const rotary_options = computed(() => {
    const rotary = (editor.definition?.axes ?? []).filter(axis => axis.kind === 'rotary').map(axis => axis.axis_id);
    return Object.fromEntries([...new Set([...rotary, ...layout.value.axes])].map(id => [id, { label: id.toUpperCase() }]));
});

/** Commits a layout. */
function set_arrangement(kind: ArrangementKind, axes: [string, string]): void {
    editor.edit([{ op: 'set', path: '/kinematics/arrangement', value: make_arrangement(kind, axes) }]);
}

/** Commits one rotary axis. */
function set_axis(index: number, value: string | null): void {
    if (value === null) return;
    const [first, second] = layout.value.axes;
    set_arrangement(layout.value.kind, index === 0 ? [value, second] : [first, value]);
}
</script>

<style scoped>
.five-axis__limits { font-size: 0.85rem; color: var(--p-text-muted-color); }
</style>
