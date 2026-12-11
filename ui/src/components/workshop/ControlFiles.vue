<template>
  <div class="files" data-testid="control-files">
    <label>Upload a G-code file to the board's card
      <input type="file" accept=".gcode,.gc,.nc,.g,.txt" data-testid="control-upload" @change="upload" />
    </label>
    <p class="files__samples">Examples (they start where the head is; read the first line of each):
      <Button v-for="sample in samples_for(machine ?? '')" :key="sample.name" size="small" text :label="sample.label" :data-testid="`add-${sample.name}`" @click="add_sample(sample)" />
    </p>
    <ul v-if="files.length > 0">
      <li v-for="file in files" :key="file.path">
        <span>{{ file.name }}</span>
        <Button size="small" severity="secondary" label="Preview" :aria-label="`Preview ${file.name}`" :data-testid="`preview-${file.name}`" @click="show(file.name)" />
        <Button size="small" severity="secondary" label="Edit" :aria-label="`Edit ${file.name}`" :data-testid="`edit-${file.name}`" @click="edit(file.name)" />
        <Button size="small" label="Play" :disabled="!can_play" :aria-label="`Play ${file.name}`" :data-testid="`play-${file.name}`" @click="emit('send', play_line(`/sd/${GCODE_DIR}/${file.name}`))" />
        <Button size="small" severity="secondary" :label="doomed === file.name ? 'Really delete' : 'Delete'" :aria-label="`Delete ${file.name}`" :data-testid="`delete-${file.name}`" @click="remove(file.name)" />
      </li>
    </ul>
    <p v-else>No files in {{ GCODE_DIR }} yet.</p>
    <div v-if="editing !== null" class="files__editor" data-testid="control-editor">
      <label :for="`edit-text-${editing.name}`">Editing {{ editing.name }} (saving replaces the file on the card)</label>
      <textarea :id="`edit-text-${editing.name}`" v-model="editing.text" rows="10" spellcheck="false" data-testid="control-editor-text" />
      <Button size="small" label="Save" data-testid="control-editor-save" @click="save_edit" />
      <Button size="small" severity="secondary" label="Close editor" data-testid="control-editor-close" @click="editing = null" />
    </div>
    <ToolpathPreview v-if="shown !== null" :name="shown.name" :text="shown.text" />
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { ref, watch } from 'vue';

// Ours
import type { SdEntry } from '@shared-types/generated';
import { use_services } from '../../services';
import { play_line } from '../../workshop/control_commands';
import { samples_for } from '../../workshop/sample_programs';
import type { SampleProgram } from '../../workshop/sample_programs';
import ToolpathPreview from './ToolpathPreview.vue';

/** The programs on the board's card: upload, play and delete. */
const props = defineProps<{ board_id: string; can_play: boolean; is_connected: boolean; machine?: string }>();
const emit = defineEmits<{ send: [line: string]; note: [text: string] }>();
const services = use_services();
/** Folder of the card that uploaded programs go to. */
const GCODE_DIR = 'gcode';
const files = ref<SdEntry[]>([]);
const doomed = ref<string | null>(null);
const shown = ref<{ name: string; text: string } | null>(null);
const editing = ref<{ name: string; text: string } | null>(null);

/** Draws a file, or hides the drawing on a second press. */
async function show(name: string): Promise<void> {
    if (shown.value?.name === name) { shown.value = null; return; }
    const read = await services.sd_cards.read_text(props.board_id, `${GCODE_DIR}/${name}`);
    if (read.is_ok) shown.value = { name, text: read.value };
    else emit('note', `Preview failed: ${read.error.message}`);
}

/** Opens a file's text for editing. */
async function edit(name: string): Promise<void> {
    const read = await services.sd_cards.read_text(props.board_id, `${GCODE_DIR}/${name}`);
    if (read.is_ok) editing.value = { name, text: read.value };
    else emit('note', `Could not open ${name}: ${read.error.message}`);
}
/** Writes the edited text back over the file. */
async function save_edit(): Promise<void> {
    const open = editing.value;
    if (open === null) return;
    await store_file(new File([open.text], open.name, { type: 'text/plain' }));
    if (shown.value?.name === open.name) shown.value = { name: open.name, text: open.text };
}

/** Reads the program folder. */
async function refresh(): Promise<void> {
    // A fresh card has no program folder yet; asking the root first avoids requesting one that is not there.
    const root = await services.sd_cards.list(props.board_id, '');
    if (!root.is_ok || !root.value.items.some(entry => entry.kind !== 'file' && entry.name === GCODE_DIR)) { files.value = []; return; }
    const listed = await services.sd_cards.list(props.board_id, GCODE_DIR);
    files.value = listed.is_ok ? listed.value.items.filter(entry => entry.kind === 'file') : [];
}
/** Copies the chosen file to the card. */
async function upload(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file === undefined) return;
    await store_file(file);
    input.value = '';
}
async function add_sample(sample: SampleProgram): Promise<void> {
    await store_file(new File([sample.text], sample.name, { type: 'text/plain' }));
}
async function store_file(file: File): Promise<void> {
    const done = await services.sd_cards.upload({ board_id: props.board_id, folder: GCODE_DIR, file, is_overwrite: true });
    emit('note', done.is_ok ? `Uploaded ${file.name}.` : `Upload failed: ${done.error.message}`);
    await refresh();
}
/** Deletes on the second press of the same file's button. */
async function remove(name: string): Promise<void> {
    if (doomed.value !== name) { doomed.value = name; return; }
    doomed.value = null;
    if (shown.value?.name === name) shown.value = null;
    const done = await services.sd_cards.remove(props.board_id, `${GCODE_DIR}/${name}`);
    emit('note', done.is_ok ? `Deleted ${name}.` : `Delete failed: ${done.error.message}`);
    await refresh();
}
watch(() => props.board_id, () => { shown.value = null; editing.value = null; });
watch(() => [props.board_id, props.is_connected], () => { void refresh(); }, { immediate: true });
</script>

<style scoped>
.files ul { list-style: none; margin: 0.3rem 0 0; padding: 0; display: grid; gap: 0.25rem; }
.files li { display: flex; gap: 0.4rem; align-items: center; }
.files li span { margin-right: auto; }
.files p { opacity: 0.7; margin: 0.3rem 0 0; }
.files__editor { display: grid; gap: 0.3rem; margin-top: 0.4rem; }
.files__editor textarea { width: 100%; background: #14161a; color: inherit; border: 1px solid #444a55; border-radius: 6px; padding: 0.5rem; font-family: monospace; }
</style>
