<template>
  <section class="recordings-table">
    <p v-if="store.recordings.length === 0">No recordings yet. Record a live session or upload a .sbrec file.</p>
    <div v-else class="recordings-table__scroll">
      <table data-testid="recordings-table">
        <thead>
          <tr><th>Name</th><th>Date (UTC)</th><th>Duration</th><th>Records</th><th>Size</th><th>Machine</th><th>Boards</th><th>Actions</th></tr>
        </thead>
        <tbody>
          <tr v-for="item in store.recordings" :key="item.id" :data-testid="`recording-${item.id}`">
            <td>
              <Button text size="small" :label="item.name" @click="void store.select(item.id)" />
              <small v-if="recording_flags(item)">{{ recording_flags(item) }}</small>
            </td>
            <td>{{ item.created_at }}</td>
            <td>{{ duration_text(item.duration_us) }}</td>
            <td>{{ item.records }}</td>
            <td>{{ size_text(item.bytes) }}</td>
            <td>{{ item.machine_id }}<template v-if="item.machine_revision !== null"> r{{ item.machine_revision }}</template></td>
            <td>{{ item.board_ids.join(', ') }}</td>
            <td class="recordings-table__actions">
              <a :href="services.recordings.download_url(item.id)" :download="`${item.id}.sbrec`">Download</a>
              <a :href="services.recordings.events_url(item.id)" :download="`${item.id}.events.jsonl`">Events</a>
              <Button size="small" text label="Rename" :data-testid="`rename-${item.id}`" :disabled="is_active(item.id)" @click="open_rename(item.id)" />
              <Button size="small" text label="Delete" :data-testid="`delete-${item.id}`" :disabled="is_active(item.id)" @click="void delete_recording(item.id)" />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <Dialog :visible="pending_rename_id !== null" modal header="Rename recording" @update:visible="pending_rename_id = null">
      <template v-if="pending_rename_id !== null">
        <label for="new-recording-name">New name</label>
        <InputText id="new-recording-name" v-model="new_name" data-testid="new-recording-name" maxlength="64" />
        <p v-if="store.error" role="alert">{{ store.error }}</p>
      </template>
      <template #footer>
        <Button text label="Cancel" @click="pending_rename_id = null" />
        <Button label="Rename" data-testid="confirm-recording" :disabled="store.is_busy" @click="void rename()" />
      </template>
    </Dialog>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Dialog from 'primevue/dialog';
import InputText from 'primevue/inputtext';
import { onBeforeUnmount, ref } from 'vue';

// Ours
import { duration_text, recording_flags, size_text } from '../../format/recording_row';
import { use_services } from '../../services';
import { use_dialog_host } from '../../stores/dialog_host';
import { use_recordings_store } from '../../stores/recordings';
import { use_view_preferences } from '../../stores/ui_preferences';

/** The library with each recording's actions. */
const store = use_recordings_store();
const services = use_services();
const host = use_dialog_host();
const preferences = use_view_preferences();
const lifetime = new AbortController();
const pending_rename_id = ref<string | null>(null);
const new_name = ref('');

/** The file being written cannot be renamed or deleted. */
function is_active(id: string): boolean {
    return store.active?.name === id;
}

/** Opens the rename editor with the current name. */
function open_rename(id: string): void {
    store.error = null;
    new_name.value = id;
    pending_rename_id.value = id;
}

/** Carries out the rename; a refusal keeps the editor open. */
async function rename(): Promise<void> {
    const id = pending_rename_id.value;
    if (id !== null && await store.rename(id, new_name.value.trim())) pending_rename_id.value = null;
}

/** Deletes an idle recording after any required confirmation. */
async function delete_recording(id: string): Promise<void> {
    if (is_active(id)) return;
    if (preferences.value.confirm_destructive) {
        const confirmed = await host.request_confirmation({
            title: 'Delete recording',
            message: `Delete ${id}? The recording file will be removed from the data folder.`,
            confirm_label: 'Delete', is_destructive: true, dedupe_key: `delete_recording:${id}`,
        }, lifetime.signal);
        if (!confirmed || lifetime.signal.aborted || is_active(id)) return;
    }
    await store.remove(id);
}

onBeforeUnmount(() => lifetime.abort());
</script>

<style scoped>
.recordings-table__scroll { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; }
th, td { text-align: left; padding: 0.3rem 0.75rem 0.3rem 0; border-bottom: 1px solid var(--p-content-border-color); }
.recordings-table__actions { display: flex; align-items: center; gap: 0.5rem; }
a { color: var(--p-primary-color); }
</style>
