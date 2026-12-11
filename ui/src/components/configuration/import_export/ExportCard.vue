<template>
  <Panel header="Export">
    <p v-if="editor.is_dirty" role="alert">Unsaved changes are not exported: save first.</p>
    <template v-if="machine_id">
      <p class="card__row">
        <a :href="services.transfer.toml_url(machine_id)" :download="`${machine_id}.toml`" data-testid="export-toml">Download definition (TOML)</a>
        <a :href="services.transfer.bundle_url(machine_id, editor.board_id)" :download="`${machine_id}.zip`" data-testid="export-bundle">Download bundle (zip: definition, tools, materials, meshes, board files)</a>
        <Button size="small" outlined data-testid="copy-toml" @click="copy">Copy TOML</Button>
      </p>
      <p v-if="note" role="status">{{ note }}</p>
      <Textarea v-if="text" :model-value="text" readonly rows="10" aria-label="Definition as TOML" fluid />
    </template>
  </Panel>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Panel from 'primevue/panel';
import Textarea from 'primevue/textarea';
import { computed, ref } from 'vue';

// Ours
import { use_services } from '../../../services';
import { use_definition_editor_store } from '../../../stores/definition_editor';

const services = use_services();
const editor = use_definition_editor_store();
const machine_id = computed(() => editor.definition?.machine_id ?? null);
const note = ref('');
const text = ref('');

/** Copies the stored definition; shows the text to copy by hand when the browser refuses. */
async function copy(): Promise<void> {
    if (!machine_id.value) return;
    const result = await services.transfer.toml(machine_id.value);
    if (!result.is_ok) {
        note.value = result.error.message;
        return;
    }
    const content = new TextDecoder().decode(result.value.bytes);
    try {
        await navigator.clipboard.writeText(content);
        note.value = 'Copied.';
        text.value = '';
    } catch (error: unknown) {
        console.error('Error in ExportCard.vue:copy, clipboard refused', error);
        note.value = 'The browser did not allow copying: select the text below.';
        text.value = content;
    }
}
</script>

<style scoped>
.card__row { display: flex; flex-wrap: wrap; align-items: center; gap: 1rem; }
</style>
