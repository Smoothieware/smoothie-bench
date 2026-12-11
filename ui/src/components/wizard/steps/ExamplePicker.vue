<template>
  <div v-if="wizard.design_id === NEW_DESIGN && examples.length > 0" class="example-picker">
    <span id="example-picker-label">Start from an example</span>
    <div role="group" aria-labelledby="example-picker-label">
      <Button
        v-for="example in examples" :key="example.id" size="small" outlined :label="example.name" :disabled="disabled"
        :data-testid="`example-${example.id}`" @click="use(example.request)"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { onMounted, shallowRef } from 'vue';
import type { DesignPreset, DesignRequest } from '@shared-types/generated';

// Ours
import { use_services } from '../../../services';
import { NEW_DESIGN, use_wizard_design } from '../../../stores/wizard_design';

/** Replaces a new design's answers with a shipped example; undo brings the previous answers back. */
defineProps<{ disabled?: boolean }>();
const services = use_services();
const wizard = use_wizard_design();
const examples = shallowRef<readonly DesignPreset[]>([]);

function use(request: DesignRequest): void {
    wizard.edit(next => Object.assign(next, structuredClone({ name: request.name, design: request.design })));
}

onMounted(async () => {
    const result = await services.design?.examples();
    if (result?.is_ok) examples.value = result.value.items;
});
</script>

<style scoped>
.example-picker div { display: flex; flex-wrap: wrap; gap: .4rem; margin-top: .3rem; }
</style>
