<template>
  <div class="kinematics-types" role="radiogroup" aria-label="Kinematics type">
    <button
      v-for="preset in KINEMATICS_PRESETS" :key="preset.preset_id" type="button" role="radio" class="kinematics-types__card"
      :aria-checked="preset.preset_id === selected" :disabled="disabled" :data-preset="preset.preset_id"
      @click="emit('choose', preset)"
    >
      <component :is="preset.icon" :size="22" />
      <strong>{{ preset.label }}</strong>
      <small>{{ preset.description }}</small>
      <small v-if="preset.arm_solution" class="kinematics-types__arm">arm_solution {{ preset.arm_solution }}<template v-if="preset.preset_id === 'five_axis'">, with A, B, C motors</template></small>
      <Tag v-else severity="warn" value="bench only: the board runs cartesian" />
    </button>
  </div>
</template>

<script setup lang="ts">
// External
import Tag from 'primevue/tag';

// Ours
import { KINEMATICS_PRESETS } from './kinematics_registry';
import type { KinematicsPreset } from './kinematics_registry';

/** The kinematics choices as cards. */
defineProps<{ selected: string; disabled?: boolean }>();
const emit = defineEmits<{ choose: [preset: KinematicsPreset] }>();
</script>

<style scoped>
.kinematics-types { display: grid; grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr)); gap: 0.5rem; }
.kinematics-types__card { display: flex; flex-direction: column; align-items: flex-start; gap: 0.2rem; padding: 0.6rem; text-align: left; cursor: pointer; color: var(--p-text-color); background: var(--p-content-background); border: 1px solid var(--p-content-border-color); border-radius: var(--p-content-border-radius); }
.kinematics-types__card[aria-checked='true'] { border-color: var(--p-primary-color); box-shadow: 0 0 0 1px var(--p-primary-color); }
.kinematics-types__card:disabled { cursor: default; opacity: 0.6; }
.kinematics-types__card small { color: var(--p-text-muted-color); }
.kinematics-types__arm { font-family: monospace; }
</style>
