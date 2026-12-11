<template>
  <section class="kinematics-section" data-testid="kinematics-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <template v-if="editor.definition">
      <KinematicsTypeSelect :selected="selected" :disabled="is_read_only" @choose="choose" />
      <FindingList path="/kinematics" />
      <p v-if="missing_axes.length > 0" role="alert">This kinematics needs the axes {{ missing_axes.join(', ') }}.</p>
      <CoreXzParams v-if="selected === 'corexz'" :board_id="board_id" />
      <MatrixParams v-else-if="selected === 'custom'" />
      <FiveAxisParams v-else-if="selected === 'five_axis'" />
      <KinematicsParams v-else :board_id="board_id" />
      <WorkspaceChart v-if="selected === 'delta'" />
      <HeadsBuilder />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, inject, ref } from 'vue';
import type { Component } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { switch_kinematics } from '../../../stores/kinematics_switch';
import { builder_read_only_key } from '../builder_keys';
import FindingList from '../fields/FindingList.vue';
import CoreXzParams from '../kinematics/CoreXzParams.vue';
import FiveAxisParams from '../kinematics/FiveAxisParams.vue';
import HeadsBuilder from '../kinematics/HeadsBuilder.vue';
import { KINEMATICS_PRESETS, preset_of } from '../kinematics/kinematics_registry';
import type { KinematicsPreset } from '../kinematics/kinematics_registry';
import KinematicsParams from '../kinematics/KinematicsParams.vue';
import KinematicsTypeSelect from '../kinematics/KinematicsTypeSelect.vue';
import MatrixParams from '../kinematics/MatrixParams.vue';
import WorkspaceChart from '../kinematics/WorkspaceChart.vue';

/** How the motors move the machine, and which heads it carries. */
defineProps<{ label: string; icon: Component }>();

const editor = use_definition_editor_store();
const is_read_only = inject(builder_read_only_key, ref(false));
const selected = computed(() => editor.definition ? preset_of(editor.definition.kinematics) : '');
/** The board whose files the settings are compared with. */
const board_id = computed(() => editor.definition?.actuators[0]?.board ?? editor.board_id);
const missing_axes = computed(() => {
    const wanted = KINEMATICS_PRESETS.find(item => item.preset_id === selected.value)?.required_axes ?? [];
    return wanted.filter(axis => !editor.definition?.axes.some(item => item.axis_id === axis));
});

/** Changes the kinematics type; choosing the current one keeps its numbers. */
function choose(preset: KinematicsPreset): void {
    if (!editor.definition || preset.preset_id === selected.value) return;
    editor.edit(switch_kinematics(editor.definition, preset.default_kinematics()));
}
</script>

<style scoped>
.kinematics-section h2 { display: flex; align-items: center; gap: 0.5rem; }
</style>
