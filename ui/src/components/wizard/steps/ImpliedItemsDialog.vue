<template>
  <Dialog v-model:visible="is_open" modal header="Items your tools usually need" :style="{ width: '38rem' }" :breakpoints="{ '960px': '95vw' }">
    <div data-testid="implied-items" class="implied">
      <p>Nothing is added until you choose it.</p>
      <ul v-if="items.length > 0" aria-label="Implied items">
        <li v-for="item in items" :key="item.entry.id">
          <div>
            <strong>{{ item.entry.name }}</strong>
            <span class="implied__tool">for {{ item.tool_name }}</span>
            <p>{{ item.reason }}</p>
            <p v-if="!item.is_addable">Not written by the generator yet; add it later in Accessories when it is.</p>
          </div>
          <Button size="small" outlined :label="`Add ${item.entry.name}`" :disabled="disabled || !item.is_addable" @click="emit('add', item.entry.id)" />
        </li>
      </ul>
      <p v-else role="status">Every implied item is already placed.</p>
    </div>
    <template #footer>
      <Button label="Add all that can be added" :disabled="disabled || addable.length === 0" @click="add_all" />
      <Button severity="secondary" label="Close" @click="is_open = false" />
    </template>
  </Dialog>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import { computed } from 'vue';

// Ours
import type { ImpliedItem } from '../../../composables/implied_items';

const is_open = defineModel<boolean>('visible', { required: true });
const props = defineProps<{ items: ImpliedItem[]; disabled: boolean }>();
const emit = defineEmits<{ add: [accessory_id: string] }>();

const addable = computed(() => props.items.filter(item => item.is_addable));

/** Adds every item the generator can draw, one request each. */
function add_all(): void {
    for (const item of addable.value) emit('add', item.entry.id);
}
</script>

<style scoped>
.implied ul { list-style: none; margin: 0; padding: 0; display: grid; gap: .75rem; }
.implied li { display: flex; justify-content: space-between; gap: 1rem; align-items: start; }
.implied p { margin: .15rem 0 0; font-size: .88rem; color: var(--p-text-muted-color); }
.implied__tool { margin-left: .5rem; font-size: .8rem; color: var(--p-text-muted-color); }
</style>
