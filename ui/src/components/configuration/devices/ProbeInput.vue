<template>
  <template v-if="index >= 0">
    <DeviceField :field="PIN" :base="`/inputs/${index}`" :board_id="board_id" />
    <DeviceField :field="LEVEL" :base="`/inputs/${index}`" :board_id="board_id" />
  </template>
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import type { DeviceField as Field } from './device_fields';
import type { DeviceEntry } from './device_patches';
import DeviceField from './DeviceField.vue';

/** The input a probe is wired to. */
const props = defineProps<{ entry: DeviceEntry; board_id: string | null }>();

const PIN: Field = { label: 'Input pin', path: 'pin', input: 'pin' };
const LEVEL: Field = { label: 'Triggered when the pin is high', path: 'active_level', input: 'flag' };
const editor = use_definition_editor_store();
const index = computed(() => editor.definition?.inputs.findIndex(item => item.input_id === props.entry.value.input) ?? -1);
</script>
