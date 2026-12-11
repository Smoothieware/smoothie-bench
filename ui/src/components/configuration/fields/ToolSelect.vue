<template>
  <EnumSelect
    :model_value="model_value" :options="options" :id="id" :label="label" :describedby="describedby"
    :disabled="disabled" is_nullable placeholder="No tool" @commit="(value: string | null) => emit('commit', value)"
  />
</template>

<script setup lang="ts">
// External
import { computed, onMounted } from 'vue';

// Ours
import { words } from '../../../format/words';
import { use_builder_library_store } from '../../../stores/builder_library';
import EnumSelect from './EnumSelect.vue';

/** A tool of the tool library. */
defineProps<{ model_value: string | null; id?: string; label?: string; describedby?: string; disabled?: boolean }>();
const emit = defineEmits<{ commit: [value: string | null] }>();

const library = use_builder_library_store();
const options = computed(() => Object.fromEntries(library.tools.map(({ tool }) => [
    tool.id, { label: `${tool.id}: ${words(tool.kind)}, ${tool.diameter_mm} mm` },
])));

onMounted(() => void library.load_tools());
</script>
