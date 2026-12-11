<template>
  <InputText
    :id="id" size="small" :model-value="model_value ?? ''" :disabled="disabled" :aria-describedby="describedby"
    @change="(event: Event) => emit('commit', (event.target as HTMLInputElement).value)"
  />
</template>

<script setup lang="ts">
// External
import InputText from 'primevue/inputtext';

/** A short text, committed when the box is left or Enter is pressed. */
defineProps<{ model_value: string | null; id?: string; describedby?: string; disabled?: boolean }>();
const emit = defineEmits<{ commit: [value: string] }>();
</script>
