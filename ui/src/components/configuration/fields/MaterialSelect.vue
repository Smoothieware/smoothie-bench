<template>
  <Select
    :model-value="model_value" :options="library.materials" option-label="name" option-value="id" size="small"
    :input-id="id" :disabled="disabled" :aria-label="label" :aria-describedby="describedby" placeholder="Choose a material"
    @update:model-value="(value: string) => emit('commit', value)"
  >
    <template #option="{ option }">
      <span class="material-select__option"><span class="material-select__swatch" :style="{ background: swatch(option.color_srgb) }" /> {{ option.name }}</span>
    </template>
    <template #value="{ value, placeholder }">
      <span v-if="chosen(value)" class="material-select__option"><span class="material-select__swatch" :style="{ background: swatch(chosen(value)!.color_srgb) }" /> {{ chosen(value)!.name }}</span>
      <span v-else>{{ value ?? placeholder }}</span>
    </template>
  </Select>
</template>

<script setup lang="ts">
// External
import Select from 'primevue/select';
import { onMounted } from 'vue';

// Ours
import type { MaterialView } from '@shared-types/generated';
import { use_builder_library_store } from '../../../stores/builder_library';

/** A material of the material table, with its colour. */
defineProps<{ model_value: string | null; id?: string; label?: string; describedby?: string; disabled?: boolean }>();
const emit = defineEmits<{ commit: [value: string] }>();

const library = use_builder_library_store();

/** The colour of a material as CSS. */
function swatch(color: readonly number[]): string {
    return `rgb(${color.join(' ')})`;
}

/** The material of an id. */
function chosen(id: string | null): MaterialView | undefined {
    return library.materials.find(item => item.id === id);
}

onMounted(() => void library.load_materials());
</script>

<style scoped>
.material-select__option { display: inline-flex; align-items: center; gap: 0.4rem; }
.material-select__swatch { width: 0.85rem; height: 0.85rem; border-radius: 2px; border: 1px solid var(--p-content-border-color); }
</style>
