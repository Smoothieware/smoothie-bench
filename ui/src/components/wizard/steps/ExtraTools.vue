<template>
  <div class="extra-tools">
    <section v-for="row in rows" :key="row.tool_instance_id" class="extra-tools__tool" :aria-label="entry_of(row)?.name">
      <header>
        <h3>{{ entry_of(row)?.name ?? row.catalogue_id }}</h3>
        <Button text size="small" severity="danger" :label="`Remove ${entry_of(row)?.name ?? row.catalogue_id}`"
          :disabled="disabled" @click="emit('remove', row.tool_instance_id)" />
      </header>
      <ToolParameterForm v-if="entry_of(row)" :entry="entry_of(row)!" :model="row" :disabled="disabled"
        @parameter="(key, value) => emit('parameter', row.tool_instance_id, key, value)" />
    </section>
    <ToolCatalogueGrid :entries="entries" :disabled="disabled || !can_add" @add="emit('add', $event)" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';

// Ours
import type { CatalogueEntry, CatalogueValue, ToolChoice } from '@shared-types/generated';
import ToolCatalogueGrid from './ToolCatalogueGrid.vue';
import ToolParameterForm from './ToolParameterForm.vue';

const props = defineProps<{ rows: ToolChoice[]; entries: CatalogueEntry[]; disabled: boolean; can_add: boolean }>();
const emit = defineEmits<{ add: [id: string]; remove: [instance: string]; parameter: [instance: string, key: string, value: CatalogueValue] }>();

/** The catalogue entry behind a configured tool. */
function entry_of(row: ToolChoice): CatalogueEntry | undefined {
    return props.entries.find(entry => entry.id === row.catalogue_id);
}
</script>

<style scoped>
.extra-tools { display: grid; gap: .75rem; }
.extra-tools__tool { display: grid; gap: .5rem; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: .75rem; }
.extra-tools__tool header { display: flex; justify-content: space-between; align-items: center; }
.extra-tools__tool h3 { margin: 0; font-size: 1rem; }
</style>
