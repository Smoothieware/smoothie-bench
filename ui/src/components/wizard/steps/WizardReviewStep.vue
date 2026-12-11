<template>
  <div class="guided__review">
    <p v-if="ready">The generated machine is ready to save.</p>
    <p v-else>Resolve blocking findings before saving.</p>
    <dl v-if="rows.length">
      <div v-for="[label, value] in rows" :key="label"><dt>{{ label }}</dt><dd>{{ value }}</dd></div>
    </dl>
    <div class="review__exports">
      <button type="button" class="p-button p-button-outlined p-button-sm" data-testid="export-wiring"
        :disabled="wiring === null" @click="save_wiring">Export wiring (CSV)</button>
      <button type="button" class="p-button p-button-outlined p-button-sm" data-testid="export-parts"
        :disabled="request === null" @click="save_parts">Export parts (CSV)</button>
      <button v-if="can_template" type="button" class="p-button p-button-outlined p-button-sm" data-testid="save-template"
        :disabled="!can_save" @click="emit('template')">Create and save as template</button>
    </div>
    <slot />
  </div>
</template>

<script setup lang="ts">
// Ours
import type { CatalogueEntry, DesignRequest, DesignWiring } from '@shared-types/generated';
import { download_text, parts_csv, wiring_csv } from '../../../composables/use_design_exports';

const props = defineProps<{
    ready: boolean;
    rows: [string, string | undefined][];
    request: DesignRequest | null;
    wiring: DesignWiring | null;
    entries: CatalogueEntry[];
    can_template: boolean;
    can_save: boolean;
}>();
const emit = defineEmits<{ template: [] }>();

/** Downloads the pin list. */
function save_wiring(): void {
    if (props.wiring !== null) download_text('wiring.csv', wiring_csv(props.wiring));
}

/** Downloads the chosen catalogue parts. */
function save_parts(): void {
    if (props.request !== null) download_text('parts.csv', parts_csv(props.request, id => props.entries.find(entry => entry.id === id)?.name ?? id));
}
</script>

<style scoped>
.review__exports { display: flex; flex-wrap: wrap; gap: .4rem; }
.guided__review { display: grid; gap: .75rem; }
.guided__review p, .guided__review dd { margin: 0; }
.guided__review dl { display: grid; gap: .5rem; }
.guided__review dl div { display: flex; gap: .5rem; justify-content: space-between; }
.guided__review dd { text-align: right; }
.guided__review dt { color: var(--p-text-muted-color); }
</style>
