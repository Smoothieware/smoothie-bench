<template>
  <section data-testid="overview-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <template v-if="definition">
      <label for="overview-name">Name</label>
      <InputText id="overview-name" :model-value="definition.name" :disabled="!editor.is_editable" data-testid="overview-name" data-field-path="/name" @change="(event: Event) => set_text('/name', event)" />
      <p>Machine id: <code>{{ definition.machine_id }}</code> (cannot be changed)</p>
      <label for="overview-description">Description</label>
      <Textarea id="overview-description" :model-value="description.draft.value" rows="4" :disabled="!editor.is_editable" data-testid="overview-description" data-field-path="/description" @update:model-value="(text: string) => description.set(text)" @blur="description.flush()" />
      <p v-if="template_of" data-testid="overview-template">Created from the template <code>{{ template_of }}</code>.</p>
      <p class="overview__chips" aria-label="Processes">
        <Tag v-for="family in families" :key="family" :value="family" severity="secondary" />
      </p>
      <WizardProvenance v-if="definition.design" :catalogue_version="definition.design.catalogue_version" />
      <MillingCard v-if="families.includes('milling')" />
      <PlotSheetCard v-if="families.includes('plotting') || definition?.plot_sheet" />
      <h3>Capabilities</h3>
      <CapabilityCards :entries="capabilities_of(definition)" />
      <h3>Setup checklist</h3>
      <SetupChecklist :items="checklist_of(definition, editor.report, has_stock)" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import InputText from 'primevue/inputtext';
import Tag from 'primevue/tag';
import Textarea from 'primevue/textarea';
import { computed } from 'vue';
import type { Component } from 'vue';

// Ours
import { use_field_commit } from '../../../composables/use_field_commit';
import { read_preference } from '../../../services/local_preferences';
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { use_definition_library_store } from '../../../stores/definition_library';
import CapabilityCards from '../overview/CapabilityCards.vue';
import MillingCard from '../overview/MillingCard.vue';
import PlotSheetCard from '../overview/PlotSheetCard.vue';
import { capabilities_of, checklist_of } from '../overview/overview_facts';
import SetupChecklist from '../overview/SetupChecklist.vue';
import WizardProvenance from '../overview/WizardProvenance.vue';

/** Name, description, capabilities and what is left to set up. */
defineProps<{ label: string; icon: Component }>();

const editor = use_definition_editor_store();
const definition = computed(() => editor.definition);
const library = use_definition_library_store();
/** The server keeps which template a machine came from beside the definition. */
const template_of = computed(() => library.summaries.find(item => item.id === definition.value?.machine_id)?.template_of ?? null);
const families = computed(() => [...new Set((definition.value?.processes ?? []).map(item => item.process.replaceAll('_', ' ')))]);

/** The browser remembers a stock once it was created. */
const has_stock = computed(() => read_preference(`stock.${definition.value?.machine_id}`, (value: unknown): value is object => typeof value === 'object' && value !== null) !== null);
/** The description saves itself after a second of quiet. */
const description = use_field_commit<string>({
    kind: 'large_text',
    model: () => definition.value?.description ?? '',
    on_commit: text => {
        if (text !== (definition.value?.description ?? '')) editor.edit([{ op: 'set', path: '/description', value: text }]);
    },
});

/** Writes a text member as one undo step. */
function set_text(path: string, event: Event): void {
    editor.edit([{ op: 'set', path, value: (event.target as HTMLInputElement | HTMLTextAreaElement).value }]);
}
</script>

<style scoped>
h2 { display: flex; align-items: center; gap: 0.5rem; }
section { display: flex; flex-direction: column; gap: 0.5rem; }
.overview__chips { display: flex; flex-wrap: wrap; gap: 0.5rem; }
</style>
