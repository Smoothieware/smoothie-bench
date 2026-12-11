<template>
  <section class="inventory" data-testid="inventory">
    <InputText v-model="text" placeholder="Find something in the workshop" aria-label="Find an item" data-testid="inventory-search" />
    <p class="inventory__count" aria-live="polite">{{ rows.length }} of {{ items.length }} items</p>
    <ul class="inventory__list">
      <li v-for="row in rows" :key="row.item.item_id" :data-testid="`inventory-${row.item.item_id}`">
        <div><strong>{{ row.item.name }}</strong><small>{{ row.where }}</small></div>
        <Button size="small" text :disabled="row.item.location === 'trash'" label="Show" :aria-label="`Show ${row.item.name}`" @click="emit('locate', row.item.item_id)" />
      </li>
    </ul>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, ref } from 'vue';

// Ours
import type { Item, Workshop } from '@shared-types/generated';
import { describe_location } from '../../workshop/inventory';

/** Inputs. */
interface Props {
    /** Every item of the workshop, trash included. */
    items: readonly Item[];
    /** The workshop, to name benches. */
    workshop: Workshop | null;
}
const props = defineProps<Props>();
const emit = defineEmits<{ locate: [item_id: string] }>();
const text = ref('');
const rows = computed(() => {
    const words = text.value.toLowerCase().split(/\s+/).filter(word => word !== '');
    return props.items
        .map(item => ({ item, where: describe_location(item.location, props.workshop) }))
        .filter(row => words.every(word => `${row.item.name} ${row.item.catalogue_id} ${row.where}`.toLowerCase().includes(word)))
        .sort((a, b) => a.item.name.localeCompare(b.item.name));
});
</script>

<style scoped>
.inventory { display: grid; gap: 0.5rem; }
.inventory__count { margin: 0; opacity: 0.6; font-size: 0.8rem; }
.inventory__list { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.35rem; }
.inventory__list li { display: flex; justify-content: space-between; align-items: center; padding: 0.35rem 0.6rem; border: 1px solid #3a3f4a; border-radius: 6px; background: #22252c; }
.inventory__list small { display: block; opacity: 0.65; }
</style>
