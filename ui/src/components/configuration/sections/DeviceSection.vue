<template>
  <section class="device-section" :data-testid="`${section_id}-section`">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <template v-if="editor.definition">
      <p v-if="section_id === 'tool-changer'">SmoothieV2 has no tool-changer module: the firmware reports each tool change, and the bench moves the tools from that, the drawbar pin and these positions.</p>
      <DeviceList v-for="list in lists" :key="list.kind" :kind="list.kind" :title="list.title" :board_id="board_id" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';
import type { Component } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import type { DeviceKind } from '../devices/device_patches';
import DeviceList from '../devices/DeviceList.vue';

/** The builder sections that are lists of process devices. */
const props = defineProps<{ label: string; icon: Component; section_id: string }>();

const LISTS: Record<string, { kind: DeviceKind; title: string }[]> = {
    spindles: [{ kind: 'spindle', title: 'Spindles' }],
    lasers: [{ kind: 'laser', title: 'Lasers' }],
    extruders: [{ kind: 'extruder', title: 'Extruders' }],
    heaters: [{ kind: 'heater', title: 'Heaters' }, { kind: 'fan', title: 'Fans' }],
    probes: [{ kind: 'probe', title: 'Probes' }],
    'tool-changer': [{ kind: 'tool_changer', title: 'Tool changers' }],
    grippers: [{ kind: 'gripper', title: 'Grippers' }, { kind: 'feeder', title: 'Feeders' }, { kind: 'relay', title: 'Relays' }, { kind: 'servo', title: 'Servos' }],
    cameras: [{ kind: 'camera', title: 'Cameras' }],
    fixtures: [{ kind: 'fixture', title: 'Fixtures and work holding' }],
};
const editor = use_definition_editor_store();
const lists = computed(() => LISTS[props.section_id] ?? []);
const board_id = computed(() => editor.definition?.actuators[0]?.board ?? editor.board_id);
</script>

<style scoped>
.device-section h2 { display: flex; align-items: center; gap: 0.5rem; }
</style>
