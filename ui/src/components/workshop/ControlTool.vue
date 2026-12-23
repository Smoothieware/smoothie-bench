<template>
  <section class="tool" aria-label="Tool" data-testid="control-tool">
    <p data-testid="tool-loaded">{{ loaded === null ? 'No tool in the machine.' : `Tool in the machine: ${loaded}.` }}</p>
    <div class="tool__row">
      <label>Select tool number
        <input v-model.number="number" type="number" min="0" max="99" :disabled="disabled" data-testid="tool-number">
      </label>
      <Button size="small" severity="secondary" :label="has_rack ? `Change to T${number}` : `Select T${number}`" :disabled="disabled" data-testid="tool-select" @click="emit('send', has_rack ? `M6 T${number}` : `T${number}`)" />
    </div>
    <p v-if="has_rack" class="tool__hint">The tool changer swaps the tool itself: the number is the rack slot.</p>
    <p v-else class="tool__hint">Swapping the cutter itself is done by hand in the workshop (open the machine's panel and exchange the tool). After a change, measure its length again with the touch plate routine under Probe routines, because the zero depends on it.</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { ref } from 'vue';

/** The loaded tool and the firmware's tool selection; with a rack the selection is a real tool change. */
defineProps<{ loaded: string | null; disabled: boolean; has_rack: boolean }>();
const emit = defineEmits<{ send: [line: string] }>();
const number = ref(0);
</script>

<style scoped>
.tool { display: grid; gap: 0.3rem; font-size: 0.85rem; }
.tool p { margin: 0; }
.tool__row { display: flex; gap: 0.5rem; align-items: end; }
.tool__row input { width: 4rem; }
.tool__hint { opacity: 0.7; }
</style>
