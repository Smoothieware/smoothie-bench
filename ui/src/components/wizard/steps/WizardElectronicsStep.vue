<template>
  <div class="electronics">
    <p>Pin assignments for one Smoothieboard Prime.</p>
    <label class="electronics__check">
      <input type="checkbox" :checked="auto_assign" :disabled="disabled" @change="emit('auto', ($event.target as HTMLInputElement).checked)">
      Assign available pins automatically
    </label>
    <label v-for="key in keys" :key="key">
      <span>{{ label_of(key) }}</span>
      <InputText :aria-label="label_of(key)" :model-value="values[key] ?? ''" :disabled="disabled"
        @change="emit('pin', key, ($event.target as HTMLInputElement).value.trim())" />
    </label>
  </div>
</template>

<script setup lang="ts">
// External
import InputText from 'primevue/inputtext';

defineProps<{ auto_assign: boolean; keys: string[]; values: Record<string, string | undefined>; disabled: boolean }>();
const emit = defineEmits<{ auto: [value: boolean]; pin: [key: string, value: string] }>();

/** Presents a wiring key as a device label. */
function label_of(key: string): string {
    return key.replaceAll('.', ' ');
}
</script>

<style scoped>
.electronics { display: grid; gap: .5rem; }
.electronics label { display: grid; gap: .25rem; }
.electronics__check { display: flex !important; gap: .5rem; align-items: center; }
</style>
