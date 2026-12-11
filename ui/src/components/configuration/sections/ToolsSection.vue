<template>
  <section data-testid="tools-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p>Shared by all machines. Changes are stored at once; built-in tools cannot be changed, only copied.</p>
    <p v-if="editor.message || library.error_message" role="alert">{{ editor.message ?? library.error_message }}</p>
    <div class="tools__bar">
      <Button size="small" data-testid="new-tool" @click="start(new_tool(), false)"><IconPlus :size="16" /> New tool</Button>
      <Button size="small" outlined @click="download">Export my tools</Button>
      <label class="tools__import">Import tools <input type="file" accept="application/json,.json" @change="upload"></label>
    </div>
    <template v-if="draft">
      <ToolDrawing :tool="draft" />
      <LibraryForm :fields="tool_fields(draft.kind)" :model_value="{ ...draft }" :locked="is_existing ? 'id' : undefined" @change="(value: Record<string, unknown>) => draft = value as unknown as ToolDefinition" @save="save" @cancel="draft = null" />
    </template>
    <DataTable :value="library.tools" size="small" data-key="tool.id">
      <Column field="tool.id" header="Id" sortable />
      <Column field="tool.kind" header="Kind" sortable />
      <Column field="tool.diameter_mm" header="Diameter (mm)" sortable />
      <Column field="tool.description" header="Description" />
      <Column header="Used by">
        <template #body="{ data }: { data: LibraryTool }">
          <span :data-testid="`used-by-${data.tool.id}`">{{ data.used_by.join(', ') }}</span>
        </template>
      </Column>
      <Column header="Actions">
        <template #body="{ data }: { data: LibraryTool }">
          <Button v-if="!data.is_builtin" size="small" text :data-testid="`edit-tool-${data.tool.id}`" @click="start(data.tool, true)">Edit</Button>
          <Button size="small" text @click="start({ ...data.tool, id: `${data.tool.id}_copy` }, false)">Copy</Button>
          <Button v-if="!data.is_builtin" size="small" text severity="danger" @click="remove(data.tool.id)">{{ confirming === data.tool.id ? 'Confirm delete' : 'Delete' }}</Button>
          <small v-else>built in</small>
        </template>
      </Column>
    </DataTable>
  </section>
</template>

<script setup lang="ts">
// External
import { IconPlus } from '@tabler/icons-vue';
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import { ref } from 'vue';
import type { Component } from 'vue';
import type { LibraryTool, ToolDefinition } from '@shared-types/generated';

// Ours
import { use_services } from '../../../services';
import { use_builder_library_store } from '../../../stores/builder_library';
import { use_library_editor_store } from '../../../stores/library_editor';
import { new_tool, tool_fields } from '../library/library_forms';
import LibraryForm from '../library/LibraryForm.vue';
import ToolDrawing from '../library/ToolDrawing.vue';

/** The tool library. */
defineProps<{ label: string; icon: Component }>();

const services = use_services();
const library = use_builder_library_store();
const editor = use_library_editor_store();
const draft = ref<ToolDefinition | null>(null);
const is_existing = ref(false);
const confirming = ref<string | null>(null);
// Asked again at every visit: saving a machine changes which tools are used.
void library.reload('tools');

/** Opens a tool in the form. */
function start(tool: ToolDefinition, existing: boolean): void {
    draft.value = { ...tool };
    is_existing.value = existing;
}

/** Stores the draft; it stays open when the server refuses it. */
async function save(): Promise<void> {
    if (draft.value && await editor.save_tool(draft.value)) draft.value = null;
}

/** Deletes on the second click. */
async function remove(id: string): Promise<void> {
    if (confirming.value !== id) {
        confirming.value = id;
        return;
    }
    confirming.value = null;
    await editor.delete_tool(id);
}

/** Saves the user's tools as a file. */
async function download(): Promise<void> {
    const result = await services.library.export_tools();
    if (!result.is_ok) {
        editor.message = result.error.message;
        return;
    }
    const url = URL.createObjectURL(new Blob([JSON.stringify(result.value, null, 2)], { type: 'application/json' }));
    const link = Object.assign(document.createElement('a'), { href: url, download: 'smoothie-bench-tools.json' });
    link.click();
    URL.revokeObjectURL(url);
}

/** Imports the chosen file. */
async function upload(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file) await editor.import_tools(await file.text());
    input.value = '';
}
</script>

<style scoped>
h2 { display: flex; align-items: center; gap: 0.5rem; }
.tools__bar { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; margin-bottom: 0.75rem; }
</style>
