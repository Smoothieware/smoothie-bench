<template>
  <FieldRow v-slot="slot" label="Tool number (motor 3 + number)" :path="`${entry.path}/actuator`">
    <UnitInput :id="slot.id" :model_value="Number(entry.value.actuator) - 3" :min="0" :max="2" :disabled="slot.is_disabled" @commit="set_tool" />
  </FieldRow>
</template>

<script setup lang="ts">
// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import FieldRow from '../fields/FieldRow.vue';
import UnitInput from '../fields/UnitInput.vue';
import { set_extruder_tool } from './device_patches';
import type { DeviceEntry } from './device_patches';

/** The tool number of an extruder, which moves its motor and heater with it. */
const props = defineProps<{ entry: DeviceEntry }>();
const editor = use_definition_editor_store();

/** Commits a tool number. */
function set_tool(tool: number | null): void {
    if (editor.definition && tool !== null) editor.edit(set_extruder_tool(editor.definition, { id: props.entry.id, tool }));
}
</script>
