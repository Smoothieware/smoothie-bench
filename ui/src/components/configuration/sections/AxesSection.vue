<template>
  <section class="axes-section" data-testid="axes-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <template v-if="editor.definition">
      <AxisTable @open="open" />
      <p v-if="extruder_motors.length > 0">Extruder motors: {{ extruder_motors.join(', ') }}.</p>
      <AxisActions :definition="editor.definition" :board_id="board_id" />
      <AxisEditorDrawer :axis_id="open_axis" :board_id="board_id" @close="open_axis = null" @closed="restore_focus" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, ref } from 'vue';
import type { Component } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import AxisActions from '../axes/AxisActions.vue';
import AxisEditorDrawer from '../axes/AxisEditorDrawer.vue';
import { ACTUATOR_NAMES } from '../axes/axis_patches';
import AxisTable from '../axes/AxisTable.vue';

/** The axes of the machine, their motors, limits and endstops. */
defineProps<{ label: string; icon: Component }>();

const editor = use_definition_editor_store();
const open_axis = ref<string | null>(null);
/** Where the focus was when the panel opened. */
let came_from: HTMLElement | null = null;
const board_id = computed(() => editor.definition?.actuators[0]?.board ?? editor.board_id);
const extruder_motors = computed(() => (editor.definition?.actuators ?? []).flatMap(item =>
    'extruder' in item.role ? [`${item.role.extruder.extruder_id} on ${ACTUATOR_NAMES[item.actuator] ?? item.actuator}`] : []));

/** Opens the editor of an axis. */
function open(axis_id: string): void {
    came_from = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    open_axis.value = axis_id;
}

/** Gives the focus back to what opened the panel. */
function restore_focus(): void {
    came_from?.focus();
}
</script>

<style scoped>
.axes-section h2 { display: flex; align-items: center; gap: 0.5rem; }
</style>
