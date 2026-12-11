<template>
  <EnumSelect
    :model_value="model_value" :options="options" :id="id" :label="label" :describedby="describedby"
    :disabled="disabled" placeholder="Choose a part of the machine" @commit="(value: string | null) => emit('commit', value)"
  />
</template>

<script setup lang="ts">
// External
import { computed } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import EnumSelect from './EnumSelect.vue';

/** A link (moving part or mount) of the machine's kinematic tree. */
defineProps<{ model_value: string | null; id?: string; label?: string; describedby?: string; disabled?: boolean }>();
const emit = defineEmits<{ commit: [value: string | null] }>();

const editor = use_definition_editor_store();
const options = computed(() => Object.fromEntries(
    (editor.definition?.tree.links ?? []).map(link => [link.link_id, { label: link.link_id }]),
));
</script>
