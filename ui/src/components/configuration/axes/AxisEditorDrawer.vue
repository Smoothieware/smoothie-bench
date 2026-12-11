<template>
  <Drawer
    :visible="index >= 0" position="right" :header="`Axis ${axis?.axis_id.toUpperCase() ?? ''}`" class="axis-drawer"
    data-testid="axis-drawer" @update:visible="(shown: boolean) => { if (!shown) emit('close'); }" @after-hide="emit('closed')"
  >
    <template v-if="axis">
      <TravelDiagram :axis="axis" :endstops="endstops" />
      <p v-for="hint in axis_hints(axis)" :key="hint" role="alert">{{ hint }}</p>
      <FindingList :path="`/axes/${index}`" />
      <FieldRow v-slot="slot" label="Kind" :path="`/axes/${index}/kind`">
        <EnumSelect :id="slot.id" :model_value="axis.kind" :options="KINDS" :disabled="slot.is_disabled" @commit="(value: string | null) => set('kind', value)" />
      </FieldRow>
      <NumberRow label="Minimum travel" :path="`/axes/${index}/min`" :unit="unit" />
      <NumberRow label="Maximum travel" :path="`/axes/${index}/max`" :unit="unit" />
      <NumberRow label="Home position" :path="`/axes/${index}/home_position`" :unit="unit" />
      <FieldRow v-slot="slot" label="Homes towards" :path="`/axes/${index}/home_direction`">
        <EnumSelect :id="slot.id" :model_value="axis.home_direction" :options="DIRECTIONS" :disabled="slot.is_disabled" @commit="(value: string | null) => set('home_direction', value)" />
      </FieldRow>
      <NumberRow
        label="Maximum speed" :path="`/axes/${index}/max_speed`" :unit="`${unit}/s`" :board_id="board_id"
        :config="name ? ['actuator', `${name}.max_rate`] : null" :expected="axis.max_speed * 60"
      />
      <NumberRow
        label="Maximum acceleration" :path="`/axes/${index}/max_acceleration`" :unit="`${unit}/s²`" :board_id="board_id"
        :config="name ? ['actuator', `${name}.acceleration`] : null"
      />
      <FieldRow v-slot="slot" label="Wraps round after a full turn" :path="`/axes/${index}/rotary_wraps`">
        <ToggleSwitch :input-id="slot.id" :model-value="axis.rotary_wraps" :disabled="slot.is_disabled" @update:model-value="(value: boolean) => set('rotary_wraps', value)" />
      </FieldRow>
      <h3>Motor</h3>
      <template v-if="name">
        <p>Driven by motor {{ binding?.actuator }} ([actuator] {{ name }}).</p>
        <NumberRow
          label="Steps per unit" :path="`/actuators/${motor}/steps_per_unit`" :unit="`steps/${unit}`" :board_id="board_id"
          :config="['actuator', `${name}.steps_per_mm`]"
        />
        <p v-if="running !== undefined" data-testid="running-steps">Running firmware: {{ running }} steps/{{ unit }}.</p>
        <FieldRow v-slot="slot" label="Motor direction reversed" :path="`/actuators/${motor}/direction_sign`">
          <ToggleSwitch :input-id="slot.id" :model-value="binding?.direction_sign === -1" :disabled="slot.is_disabled" @update:model-value="(value: boolean) => editor.edit([{ op: 'set', path: `/actuators/${motor}/direction_sign`, value: value ? -1 : 1 }])" />
        </FieldRow>
        <NumberRow label="Gear ratio" :path="`/actuators/${motor}/gear_ratio`" />
      </template>
      <p v-else>No motor of its own: the kinematics drives this axis through several motors, or none is bound.</p>
      <EndstopList :axis_id="axis.axis_id" :board_id="board_id" :unit="unit" />
      <Button severity="danger" outlined :disabled="is_read_only" data-testid="remove-axis" @click="remove"><IconTrash :size="16" /> Remove axis</Button>
    </template>
  </Drawer>
</template>

<script setup lang="ts">
// External
import { IconTrash } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Drawer from 'primevue/drawer';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed, inject, ref, watch } from 'vue';

// Ours
import { use_builder_library_store } from '../../../stores/builder_library';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { builder_read_only_key } from '../builder_keys';
import EnumSelect from '../fields/EnumSelect.vue';
import FieldRow from '../fields/FieldRow.vue';
import FindingList from '../fields/FindingList.vue';
import { ACTUATOR_NAMES, axis_hints, remove_axis } from './axis_patches';
import EndstopList from './EndstopList.vue';
import NumberRow from './NumberRow.vue';
import TravelDiagram from './TravelDiagram.vue';

/** Every setting of one axis, of the motor that drives it and of its endstops (spec 07 A.1). */
const props = defineProps<{ axis_id: string | null; board_id: string | null }>();
const emit = defineEmits<{ close: []; closed: [] }>();

const KINDS = { linear: { label: 'Slides' }, rotary: { label: 'Turns' } };
const DIRECTIONS = { min: { label: 'Minimum' }, max: { label: 'Maximum' }, none: { label: 'Does not home' } };
const editor = use_definition_editor_store();
const library = use_builder_library_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const index = computed(() => editor.definition?.axes.findIndex(item => item.axis_id === props.axis_id) ?? -1);
const axis = computed(() => editor.definition?.axes[index.value]);
const unit = computed(() => axis.value?.kind === 'rotary' ? '°' : 'mm');
const motor = computed(() => editor.definition?.actuators.findIndex(item => 'motion' in item.role && item.role.motion.axis === props.axis_id) ?? -1);
const binding = computed(() => editor.definition?.actuators[motor.value]);
const name = computed(() => binding.value ? ACTUATOR_NAMES[binding.value.actuator] : undefined);
/** The steps per unit the running board declared for this motor. */
const running = computed(() => library.declarations[props.board_id ?? '']?.actuators.find(item => item.actuator === binding.value?.actuator)?.steps_per_mm);

// Side effect only: ask the board again each time an axis is opened.
watch(() => [props.axis_id, props.board_id] as const, ([axis_id, board]) => {
    if (axis_id && board) void library.load_declarations(board);
}, { immediate: true });
const endstops = computed(() => editor.definition?.endstops.filter(item => item.axis === props.axis_id) ?? []);

/** Commits one setting of the axis. */
function set(member: string, value: unknown): void {
    editor.edit([{ op: 'set', path: `/axes/${index.value}/${member}`, value }]);
}

/** Removes the axis and closes the panel. */
function remove(): void {
    if (editor.definition && props.axis_id) editor.edit(remove_axis(editor.definition, props.axis_id));
    emit('close');
}
</script>

<style>
.axis-drawer.p-drawer { width: min(34rem, 100vw); }
</style>
