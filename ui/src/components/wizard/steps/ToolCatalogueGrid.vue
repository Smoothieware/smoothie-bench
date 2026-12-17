<template>
  <section class="tool-grid" aria-label="Tool catalogue">
    <h3>Add a tool</h3>
    <div v-for="group in groups" :key="group.family" class="tool-grid__group">
      <h4>{{ group.family }}</h4>
      <ul>
        <li v-for="entry in group.entries" :key="entry.id">
          <div>
            <strong>{{ entry.name }}</strong>
            <span class="tool-grid__support">{{ entry.support }}</span>
            <p>{{ entry.summary }}</p>
            <p v-if="needs_other(entry)">Needs other parts first (a rack or other required equipment).</p>
          </div>
          <Button size="small" outlined :label="`Add ${entry.name}`" :disabled="disabled || needs_other(entry)" @click="emit('add', entry.id)" />
        </li>
      </ul>
    </div>
    <p v-if="groups.length === 0">The catalogue has no tools.</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed } from 'vue';

// Ours
import type { CatalogueEntry } from '@shared-types/generated';

const props = defineProps<{ entries: CatalogueEntry[]; disabled: boolean }>();
const emit = defineEmits<{ add: [id: string] }>();

/** True for a tool that depends on other catalogue parts, which this step cannot place on its own. */
function needs_other(entry: CatalogueEntry): boolean {
    return entry.requires.length > 0 || entry.requires_any_of.length > 0;
}

/** Tool entries grouped by family, in catalogue order. */
const groups = computed(() => {
    const by_family = new Map<string, CatalogueEntry[]>();
    for (const entry of props.entries) {
        const family = by_family.get(entry.family);
        if (family === undefined) by_family.set(entry.family, [entry]);
        else family.push(entry);
    }
    return [...by_family].map(([family, entries]) => ({ family, entries }));
});
</script>

<style scoped>
.tool-grid { display: grid; gap: .75rem; }
.tool-grid ul { list-style: none; margin: 0; padding: 0; display: grid; gap: .5rem; }
.tool-grid li { display: flex; justify-content: space-between; gap: 1rem; align-items: start; }
.tool-grid p { margin: .15rem 0 0; font-size: .88rem; color: var(--p-text-muted-color); }
.tool-grid__support { margin-left: .5rem; font-size: .8rem; color: var(--p-text-muted-color); }
</style>
