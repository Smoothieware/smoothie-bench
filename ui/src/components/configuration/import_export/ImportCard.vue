<template>
  <Panel header="Import">
    <label class="card__row">Machine file (.toml, .json or bundle .zip) <input type="file" accept=".toml,.json,.zip" data-testid="import-file" @change="pick"></label>
    <div v-if="transfer.preview" data-testid="import-preview">
      <h3>{{ transfer.preview.name }} ({{ transfer.preview.machine_id }})</h3>
      <p v-if="transfer.preview.carried.length">Carries: {{ transfer.preview.carried.map(entry => `${entry.kind} ${entry.id}`).join(', ') }}. Entries that exist already are kept.</p>
      <ul v-if="findings.length">
        <li v-for="(finding, index) in findings" :key="index">{{ finding.code }}: {{ finding.message }}</li>
      </ul>
      <p v-if="transfer.preview.exists" role="alert">A machine with this id exists. Give another id, or replace it.</p>
      <p class="card__row">
        <label v-if="transfer.preview.exists">New id <InputText v-model="new_id" size="small" data-testid="import-new-id" /></label>
        <Button size="small" data-testid="import-confirm" :disabled="is_blocked || (transfer.preview.exists && !new_id)" @click="accept">Import</Button>
        <Button v-if="transfer.preview.exists" size="small" severity="danger" outlined data-testid="import-replace" :disabled="is_blocked" @click="replace">{{ is_replacing ? 'Confirm: overwrite the machine' : 'Replace existing' }}</Button>
        <Button size="small" text @click="transfer.cancel()">Cancel</Button>
      </p>
    </div>
    <h3>From a board's config.ini</h3>
    <p class="card__row">
      <Select v-model="board_id" :options="boards.board_ids" placeholder="Board" aria-label="Board to read" size="small" />
      <label>Name <InputText v-model="config_name" size="small" /></label>
      <Button size="small" outlined data-testid="read-config" :disabled="!board_id || !config_name" @click="board_id && transfer.read_config(board_id, config_name)">Read configuration</Button>
    </p>
    <div v-if="transfer.draft" data-testid="config-draft">
      <p>{{ transfer.draft.name }}: {{ transfer.draft.axes.length }} axes, {{ transfer.draft.peripherals.length }} devices. Sizes and tool data that config.ini does not hold are defaults: check them after creating.</p>
      <template v-if="defaulted.length">
        <p>Not found in config.ini, so defaulted:</p>
        <ul data-testid="config-defaulted">
          <li v-for="item in defaulted" :key="item.path"><code>{{ item.path }}</code>: {{ item.note }}</li>
        </ul>
      </template>
      <Button size="small" data-testid="create-from-config" @click="transfer.create_draft()">Create this machine</Button>
    </div>
  </Panel>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import Panel from 'primevue/panel';
import Select from 'primevue/select';
import { computed, ref } from 'vue';

// Ours
import { use_compatibility_store } from '../../../stores/compatibility';
import { use_machine_transfer_store } from '../../../stores/machine_transfer';

const transfer = use_machine_transfer_store();
const boards = use_compatibility_store();
const new_id = ref('');
const is_replacing = ref(false);
const board_id = ref<string | null>(null);
const config_name = ref('');
const defaulted = computed(() => (transfer.draft?.field_notes ?? []).filter(item => item.origin === 'defaulted'));
const findings = computed(() => [...transfer.preview?.errors ?? [], ...transfer.preview?.warnings ?? []]);
const is_blocked = computed(() => transfer.is_busy || (transfer.preview?.errors.length ?? 0) > 0);

/** Previews the chosen file. */
async function pick(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    new_id.value = '';
    is_replacing.value = false;
    if (file) await transfer.choose(file);
    input.value = '';
}

/** Imports under the file's id, or the new one. */
async function accept(): Promise<void> {
    await transfer.confirm(transfer.preview?.exists ? { machine_id: new_id.value } : {});
}

/** Overwrites on the second click. */
async function replace(): Promise<void> {
    if (!is_replacing.value) {
        is_replacing.value = true;
        return;
    }
    is_replacing.value = false;
    await transfer.confirm({ replace: true });
}
</script>

<style scoped>
.card__row { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; }
</style>
