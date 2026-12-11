<template>
  <section class="accessories" aria-label="Accessories">
    <p>Accessories without a device model are drawn as shapes on a link of the machine. Others are listed but cannot be written yet.</p>
    <ul class="accessories__placed" aria-label="Placed accessories">
      <li v-for="row in placed" :key="row.instance_id">
        <strong>{{ name_of(row.catalogue_id) }}</strong>
        <select :aria-label="`Link of ${row.instance_id}`" :value="row.parent_link" :disabled="disabled"
          @change="emit('move', row.instance_id, ($event.target as HTMLSelectElement).value)">
          <option v-for="link in links" :key="link" :value="link">{{ link }}</option>
        </select>
        <Button size="small" text :label="`Remove ${row.instance_id}`" :disabled="disabled" @click="emit('remove', row.instance_id)" />
      </li>
      <li v-if="placed.length === 0">No accessories placed.</li>
    </ul>
    <div v-for="group in groups" :key="group.family" class="accessories__group">
      <h4>{{ group.family }}</h4>
      <ul>
        <li v-for="entry in group.entries" :key="entry.id">
          <div>
            <strong>{{ entry.name }}</strong>
            <span class="accessories__support">{{ entry.support }}</span>
            <p>{{ entry.summary }}</p>
            <p v-if="!is_shape_only(entry)">Not written by the generator yet.</p>
          </div>
          <Button size="small" outlined :label="`Add ${entry.name}`" :disabled="disabled || !is_shape_only(entry)"
            @click="emit('add', entry.id, links[0] ?? 'frame')" />
        </li>
      </ul>
    </div>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed } from 'vue';

// Ours
import type { AccessoryPlacement, CatalogueEntry } from '@shared-types/generated';
import { ACCESSORY_LINKS, SHAPE_ONLY_MAPPING } from '../../../composables/use_accessories';

const props = defineProps<{ entries: CatalogueEntry[]; placed: AccessoryPlacement[]; disabled: boolean }>();
const emit = defineEmits<{ add: [id: string, link: string]; remove: [instance: string]; move: [instance: string, link: string] }>();
const links = [...ACCESSORY_LINKS];

/** True for an accessory the generator can draw on a link. */
function is_shape_only(entry: CatalogueEntry): boolean {
    return entry.maps_to === SHAPE_ONLY_MAPPING;
}

/** Display name of a catalogue id. */
function name_of(id: string): string {
    return props.entries.find(entry => entry.id === id)?.name ?? id;
}

/** Entries grouped by family in catalogue order. */
const groups = computed(() => {
    const by_family = new Map<string, CatalogueEntry[]>();
    for (const entry of props.entries) by_family.set(entry.family, [...(by_family.get(entry.family) ?? []), entry]);
    return [...by_family].map(([family, entries]) => ({ family, entries }));
});
</script>

<style scoped>
.accessories { display: grid; gap: .75rem; }
.accessories ul { list-style: none; margin: 0; padding: 0; display: grid; gap: .5rem; }
.accessories li { display: flex; justify-content: space-between; gap: 1rem; align-items: start; }
.accessories p { margin: .15rem 0 0; font-size: .88rem; color: var(--p-text-muted-color); }
.accessories__support { margin-left: .5rem; font-size: .8rem; color: var(--p-text-muted-color); }
</style>
