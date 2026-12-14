<template>
  <aside class="trash" role="dialog" aria-label="Trash" data-testid="workshop-trash">
    <strong>Trash</strong>
    <p v-if="items.length === 0" class="trash__hint">The trash is empty.</p>
    <ul v-else><li v-for="item in items" :key="item.item_id"><span>{{ item.name }}</span> <Button size="small" text label="Restore" :aria-label="`Restore ${item.name}`" :data-testid="`restore-${item.item_id}`" @click="emit('restore', item.item_id)" /></li></ul>
    <Button size="small" text label="Close" @click="emit('close')" />
  </aside>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import type { Item } from '@shared-types/generated';

defineProps<{ items: Item[] }>();
const emit = defineEmits<{ restore: [item_id: string]; close: [] }>();
</script>

<style scoped>
.trash { position: absolute; left: 0.75rem; top: 6.25rem; width: 16rem; display: grid; gap: 0.4rem; background: rgba(34, 37, 44, 0.95); padding: 0.75rem; border-radius: 8px; z-index: 12; }
.trash ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.25rem; }
.trash li { display: flex; justify-content: space-between; align-items: center; }
.trash__hint { opacity: 0.7; margin: 0; }
</style>
