<template>
  <section data-testid="sd-card" @dragover.prevent @drop.prevent="on_drop">
    <SdImageCard :board_id="board_id" :is_running="is_running" @changed="void open('')" />
    <nav aria-label="Folder">
      <Button size="small" text label="Card" @click="void open('')" />
      <template v-for="crumb in breadcrumbs(folder)" :key="crumb.path">
        / <Button size="small" text :label="crumb.name" @click="void open(crumb.path)" />
      </template>
    </nav>
    <p v-if="is_running">The board is running: it sees changes made here, and it can change files at the same time.</p>
    <div class="sd__bar">
      <Button size="small" text label="Refresh" data-testid="sd-refresh" @click="void open(folder)" />
      <label>Add files, or drop them here <input type="file" multiple data-testid="sd-upload" @change="on_pick"></label>
      <InputText v-model="folder_name" placeholder="New folder name" aria-label="New folder name" size="small" />
      <Button size="small" outlined label="Make folder" :disabled="folder_name.trim() === ''" @click="void make_folder()" />
    </div>
    <p v-if="progress" aria-live="polite" data-testid="sd-progress">{{ progress }}</p>
    <p v-if="message" role="alert" data-testid="sd-message">{{ message }}</p>
    <div v-if="conflict" role="alert" class="sd__bar">
      {{ conflict.name }} is already on the card.
      <Button size="small" label="Overwrite" @click="void answer_conflict(true)" />
      <Button size="small" severity="secondary" label="Skip" @click="void answer_conflict(false)" />
    </div>
    <DataTable :value="entries" size="small" data-key="path">
      <template #empty>This folder is empty.</template>
      <Column header="Name">
        <template #body="{ data }: { data: SdEntry }">
          <Button v-if="data.kind === 'directory'" size="small" text :label="`${data.name}/`" @click="void open(data.path)" />
          <template v-else>
            <a :href="services.sd_cards.download_url(board_id, data.path)" :download="data.name">{{ data.name }}</a>
            <Button v-if="is_text_file(data)" size="small" text label="Open" :data-testid="`sd-open-${data.name}`" @click="void view(data)" />
          </template>
        </template>
      </Column>
      <Column header="Size, bytes">
        <template #body="{ data }: { data: SdEntry }">{{ data.kind === 'file' ? data.size_bytes : '' }}</template>
      </Column>
      <Column header="Changed (UTC)">
        <template #body="{ data }: { data: SdEntry }">{{ data.modified_at.replace('T', ' ').replace('Z', '') }}</template>
      </Column>
      <Column header="">
        <template #body="{ data }: { data: SdEntry }">
          <Button
            size="small" text severity="danger" :data-testid="`sd-delete-${data.name}`"
            :label="confirming === data.path ? 'Confirm delete' : 'Delete'" @click="void remove(data.path)"
          />
        </template>
      </Column>
    </DataTable>
    <form v-if="opened" class="sd__editor" data-testid="sd-editor" @submit.prevent="void save_opened()">
      <h4>{{ opened.path }}</h4>
      <textarea v-model="opened.text" rows="12" spellcheck="false" class="p-inputtext" :readonly="is_checked_file(opened.name)" aria-label="File contents" />
      <p v-if="is_checked_file(opened.name)">Edit {{ opened.name }} on its own tab, where it is checked.</p>
      <div class="sd__bar">
        <Button v-if="!is_checked_file(opened.name)" type="submit" size="small" label="Save to card" data-testid="sd-save" />
        <Button size="small" severity="secondary" label="Close" @click="opened = null" />
      </div>
    </form>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import Column from 'primevue/column';
import DataTable from 'primevue/datatable';
import InputText from 'primevue/inputtext';
import { onMounted, ref, shallowRef } from 'vue';
import type { SdEntry } from '@shared-types/generated';

// Ours
import { breadcrumbs, inside } from '../../format/sd_path';
import { use_services } from '../../services';
import SdImageCard from './SdImageCard.vue';

/** The files on one board's card. */
const props = defineProps<{ board_id: string; is_running: boolean }>();
const services = use_services();
const folder = ref('');
const entries = shallowRef<SdEntry[]>([]);
const message = ref<string | null>(null);
const conflict = shallowRef<File | null>(null);
const folder_name = ref('');
const confirming = ref<string | null>(null);
const progress = ref<string | null>(null);
const opened = ref<{ name: string; path: string; folder: string; text: string } | null>(null);
const TEXT_NAME = /\.(gcode|nc|g|ngc|tap|txt|ini|md|json|csv|log)$/i;
let waiting: File[] = [];
let asked = 0;

/** Shows a folder; a late listing of another folder is dropped. */
async function open(path: string): Promise<void> {
    folder.value = path;
    confirming.value = null;
    const mine = ++asked;
    const result = await services.sd_cards.list(props.board_id, path);
    if (mine !== asked) return;
    entries.value = result.is_ok ? result.value.items : [];
    if (!result.is_ok) message.value = result.error.message;
}

/** Uploads the waiting files one by one, stopping to ask about one that exists. */
async function upload_waiting(): Promise<void> {
    while (waiting.length > 0 && conflict.value === null) {
        const file = waiting.shift()!;
        progress.value = `Uploading ${file.name}, ${waiting.length} more waiting`;
        const result = await services.sd_cards.upload({ board_id: props.board_id, folder: folder.value, file, is_overwrite: false });
        if (!result.is_ok && result.error.code === 'file_exists') conflict.value = file;
        else if (!result.is_ok) message.value = `${file.name}: ${result.error.message}`;
    }
    progress.value = null;
    await open(folder.value);
}

/** Overwrites or skips the file in question, then goes on. */
async function answer_conflict(is_overwrite: boolean): Promise<void> {
    const file = conflict.value;
    conflict.value = null;
    if (file && is_overwrite) {
        const result = await services.sd_cards.upload({ board_id: props.board_id, folder: folder.value, file, is_overwrite: true });
        if (!result.is_ok) message.value = `${file.name}: ${result.error.message}`;
    }
    await upload_waiting();
}

/** Takes the picked files. */
function on_pick(event: Event): void {
    const input = event.target as HTMLInputElement;
    message.value = null;
    waiting = Array.from(input.files ?? []);
    input.value = '';
    void upload_waiting();
}

/** Files dropped on the card are uploaded like picked ones. */
function on_drop(event: DragEvent): void {
    message.value = null;
    waiting = Array.from(event.dataTransfer?.files ?? []);
    void upload_waiting();
}

/** The two files with their own checked editors. */
function is_checked_file(name: string): boolean {
    return name === 'config.ini' || name === 'simulation.ini';
}

/** Small text files can be read and edited here. */
function is_text_file(entry: SdEntry): boolean {
    return TEXT_NAME.test(entry.name) && entry.size_bytes <= 1_048_576;
}

/** Opens a text file below the list. */
async function view(entry: SdEntry): Promise<void> {
    const result = await services.sd_cards.read_text(props.board_id, entry.path);
    message.value = result.is_ok ? null : result.error.message;
    if (result.is_ok) opened.value = { name: entry.name, path: entry.path, folder: folder.value, text: result.value };
}

/** Writes the edited text back over the file it came from. */
async function save_opened(): Promise<void> {
    const file = opened.value;
    if (file === null) return;
    const result = await services.sd_cards.upload({ board_id: props.board_id, folder: file.folder, file: new File([file.text], file.name), is_overwrite: true });
    message.value = result.is_ok ? `Saved ${file.path}.` : result.error.message;
    await open(folder.value);
}

/** Makes a folder here. */
async function make_folder(): Promise<void> {
    const result = await services.sd_cards.make_folder(props.board_id, inside(folder.value, folder_name.value.trim()));
    message.value = result.is_ok ? null : result.error.message;
    if (result.is_ok) folder_name.value = '';
    await open(folder.value);
}

/** Deletes on the second click. */
async function remove(path: string): Promise<void> {
    if (confirming.value !== path) {
        confirming.value = path;
        return;
    }
    const result = await services.sd_cards.remove(props.board_id, path);
    message.value = result.is_ok ? null : result.error.code === 'protected_file'
        ? 'config.ini is protected: the board cannot start without it.' : result.error.message;
    await open(folder.value);
}

/** Opens the card at gcode/ when it has one, else at its top. */
async function open_start(): Promise<void> {
    await open('');
    const programs = entries.value.find(entry => entry.kind === 'directory' && entry.name === 'gcode');
    if (programs && folder.value === '') await open(programs.path);
}

onMounted(() => void open_start());
</script>

<style scoped>
.sd__editor textarea { width: 100%; font-family: monospace; }
.sd__bar { display: flex; flex-wrap: wrap; gap: 1rem; align-items: center; margin: 0.5rem 0; }
a { color: var(--p-primary-color); }
</style>
