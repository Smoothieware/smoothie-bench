<template>
  <main class="configuration" data-testid="configuration-page">
    <SectionNav />
    <div class="configuration__body">
      <ErrorBoundary v-if="section === null" label="Machine library">
        <DefinitionListPanel @created="void router.push('/configuration/overview')" />
      </ErrorBoundary>
      <template v-else>
        <ErrorBoundary label="Editor header"><ConfigurationHeader /></ErrorBoundary>
        <p v-if="editor.editor_state === 'empty'" class="configuration__empty">
          No machine is selected. <router-link to="/configuration/machines">Choose or create one.</router-link>
        </p>
        <p v-else-if="editor.editor_state === 'failed'" role="alert">
          The machine could not be loaded.
          <Button size="small" text label="Retry" @click="void open_active()" />
        </p>
        <div v-else class="configuration__columns">
          <ErrorBoundary :key="section.section_id" :label="section.label">
            <component :is="section.component" :key="section.section_id" :label="section.label" :icon="section.icon" :section_id="section.section_id" />
          </ErrorBoundary>
          <Panel header="Preview" toggleable>
            <ErrorBoundary label="Preview"><DefinitionPreviewViewport /></ErrorBoundary>
          </Panel>
        </div>
        <EditorDialogs />
        <CompatibilityDialogs />
      </template>
    </div>
  </main>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Panel from 'primevue/panel';
import { computed, onBeforeUnmount, onMounted, provide, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';

// Ours
import { builder_read_only_key } from '../components/configuration/builder_keys';
import CompatibilityDialogs from '../components/configuration/compatibility/CompatibilityDialogs.vue';
import ConfigurationHeader from '../components/configuration/ConfigurationHeader.vue';
import DefinitionListPanel from '../components/configuration/DefinitionListPanel.vue';
import DefinitionPreviewViewport from '../components/configuration/DefinitionPreviewViewport.vue';
import EditorDialogs from '../components/configuration/EditorDialogs.vue';
import { find_section } from '../components/configuration/section_registry';
import SectionNav from '../components/configuration/SectionNav.vue';
import ErrorBoundary from '../components/ErrorBoundary.vue';
import { use_builder_commands } from '../composables/use_builder_commands';
import { use_board_checks } from '../composables/use_board_checks';
import { use_definition_lock } from '../composables/use_definition_lock';
import { use_editor_shortcuts } from '../composables/use_editor_shortcuts';
import { use_definition_editor_store } from '../stores/definition_editor';
import { use_definition_library_store } from '../stores/definition_library';

const route = useRoute();
const router = useRouter();
const library = use_definition_library_store();
const editor = use_definition_editor_store();
const active_id = computed(() => library.active_summary?.id ?? null);
/** The section of the address; null shows the machine library. */
const section = computed(() => find_section(String(route.params.section ?? '')));

provide(builder_read_only_key, computed(() => !editor.is_editable));
use_definition_lock(active_id);
use_editor_shortcuts();
use_builder_commands();
use_board_checks(() => active_id.value);

/** Opens the active machine in the editor (keeping the previous one's unsaved edits as a draft). */
async function open_active(): Promise<void> {
    await editor.close();
    if (active_id.value !== null) {
        await editor.load(active_id.value);
    }
}

/** An address without a known section goes to the overview, or to the library when no machine is chosen. */
function redirect(): void {
    const asked = String(route.params.section ?? '');
    if (route.name === 'configuration' && asked !== 'machines' && find_section(asked) === null) {
        void router.replace({ path: `/configuration/${active_id.value === null ? 'machines' : 'overview'}`, query: route.query });
    }
}

/** Focuses the first field under the pointer a finding linked to, once its section has drawn it. */
async function focus_field(path: string): Promise<void> {
    for (let attempt = 0; attempt < 30; attempt += 1) {
        const row = document.querySelector<HTMLElement>(`[data-field-path="${CSS.escape(path)}"], [data-field-path^="${CSS.escape(path)}/"]`);
        if (row) {
            row.scrollIntoView({ block: 'center' });
            row.querySelector<HTMLElement>('input, select, button, [tabindex]')?.focus();
            return;
        }
        await new Promise(resolve => setTimeout(resolve, 100));
    }
}

watch(() => route.query.focus, path => { if (typeof path === 'string') void focus_field(path); }, { immediate: true });

/** Open the machine named by a compatibility link when it exists in the library. */
function open_linked_machine(): void {
    const machine = route.query.machine;
    if (route.name === 'configuration' && section.value?.section_id === 'compatibility' && typeof machine === 'string') {
        library.activate(machine);
    }
}

// Side effects only: load what the selection names, and correct unknown addresses.
watch(active_id, () => void open_active(), { immediate: true });
watch(() => route.params.section, () => redirect());
watch(() => [route.params.section, route.query.machine], open_linked_machine);
onMounted(async () => {
    await library.refresh();
    open_linked_machine();
    redirect();
});
onBeforeUnmount(() => void editor.close());
</script>

<style>
.configuration { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 1.25rem; align-items: start; }
.configuration__body { display: flex; flex-direction: column; gap: 1rem; min-width: 0; }
.configuration__columns { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 1rem; align-items: start; }
.configuration__columns > * { min-width: 0; }
/* The collapsible panel wraps its content in a grid, which would otherwise keep the 3D canvas at its first width. */
.configuration__columns .p-panel-content-container { grid-template-columns: minmax(0, 1fr); }
.configuration__columns .p-panel-content-wrapper, .configuration__columns .p-panel-content, .configuration__columns .preview { min-width: 0; }
@media (max-width: 70rem) { .configuration__columns { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 40rem) {
    .configuration { grid-template-columns: minmax(0, 1fr); }
    .configuration .section-nav { flex-direction: row; flex-wrap: wrap; min-width: 0; }
}
.configuration__empty { color: var(--p-text-muted-color); }
</style>
