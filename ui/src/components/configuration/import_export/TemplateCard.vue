<template>
  <Panel header="Save as template">
    <p>Stores the saved machine with its board files as a template of your own.</p>
    <p class="card__row">
      <label>Template id <InputText v-model="template_id" size="small" data-testid="template-id" /></label>
      <label>Name <InputText v-model="name" size="small" data-testid="template-title" /></label>
      <Button size="small" data-testid="save-template" :disabled="!is_ready" @click="save">Save as template</Button>
    </p>
    <small v-if="template_id && !is_id">Lower-case letters, digits and _, starting with a letter.</small>
  </Panel>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import Panel from 'primevue/panel';
import { computed, ref } from 'vue';

// Ours
import { use_definition_editor_store } from '../../../stores/definition_editor';
import { use_machine_transfer_store } from '../../../stores/machine_transfer';

const editor = use_definition_editor_store();
const transfer = use_machine_transfer_store();
const template_id = ref('');
const name = ref('');
const is_id = computed(() => /^[a-z][a-z0-9_]{0,47}$/.test(template_id.value));
const is_ready = computed(() => is_id.value && name.value.trim() !== '' && !editor.is_dirty && !transfer.is_busy);

/** Saves, then clears the form. */
async function save(): Promise<void> {
    const machine_id = editor.definition?.machine_id;
    if (machine_id && await transfer.save_as_template(machine_id, template_id.value, name.value.trim())) {
        template_id.value = '';
        name.value = '';
    }
}
</script>

<style scoped>
.card__row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; }
</style>
