<template>
  <section data-testid="materials-section">
    <h2><component :is="icon" :size="20" /> {{ label }}</h2>
    <p>Shared by all machines. Changes are stored at once; built-in materials cannot be changed, only copied. Air is not listed.</p>
    <p v-if="editor.message || library.error_message" role="alert">{{ editor.message ?? library.error_message }}</p>
    <Button size="small" data-testid="new-material" @click="start(null, '')"><IconPlus :size="16" /> New material</Button>
    <LibraryForm v-if="draft" :fields="MATERIAL_FIELDS" :model_value="{ ...draft }" :locked="is_existing ? 'name' : undefined" @change="(value: Record<string, unknown>) => draft = value as unknown as MaterialEntry" @save="save" @cancel="draft = null" />
    <DataTable :value="library.materials" size="small" data-key="id">
      <Column header="Colour">
        <template #body="{ data }: { data: MaterialView }"><span class="swatch" :style="{ background: to_hex(data.color_srgb) }" :title="to_hex(data.color_srgb)" /></template>
      </Column>
      <Column field="name" header="Name" sortable />
      <Column field="category" header="Category" sortable />
      <Column field="density_g_cm3" header="Density (g/cm³)" sortable />
      <Column header="Actions">
        <template #body="{ data }: { data: MaterialView }">
          <Button v-if="!data.is_builtin" size="small" text :data-testid="`edit-material-${data.id}`" @click="start(data, data.name)">Edit</Button>
          <Button size="small" text @click="start(data, `${data.name}_copy`, false)">Copy</Button>
          <Button v-if="!data.is_builtin" size="small" text severity="danger" @click="remove(data.id)">{{ confirming === data.id ? 'Confirm delete' : 'Delete' }}</Button>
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
import type { MaterialEntry, MaterialView } from '@shared-types/generated';

// Ours
import { use_builder_library_store } from '../../../stores/builder_library';
import { use_library_editor_store } from '../../../stores/library_editor';
import { material_entry, MATERIAL_FIELDS, to_hex } from '../library/library_forms';
import LibraryForm from '../library/LibraryForm.vue';

/** The material table. */
defineProps<{ label: string; icon: Component }>();

const library = use_builder_library_store();
const editor = use_library_editor_store();
const draft = ref<MaterialEntry | null>(null);
const is_existing = ref(false);
const confirming = ref<string | null>(null);
void library.load_materials();

/** Opens a material in the form, under a name; a copy or a new one may still be renamed. */
function start(view: MaterialView | null, name: string, existing = view !== null): void {
    draft.value = { ...material_entry(view), name };
    is_existing.value = existing;
}

/** Stores the draft; it stays open when the server refuses it. */
async function save(): Promise<void> {
    if (draft.value && await editor.save_material(draft.value)) draft.value = null;
}

/** Deletes on the second click. */
async function remove(id: string): Promise<void> {
    if (confirming.value !== id) {
        confirming.value = id;
        return;
    }
    confirming.value = null;
    await editor.delete_material(id);
}
</script>

<style scoped>
h2 { display: flex; align-items: center; gap: 0.5rem; }
.swatch { display: inline-block; width: 1.25rem; height: 1.25rem; border-radius: 4px; border: 1px solid var(--p-content-border-color); }
</style>
