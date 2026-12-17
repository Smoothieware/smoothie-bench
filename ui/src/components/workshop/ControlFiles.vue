<template>
  <div ref="root" class="files" data-testid="control-files" :aria-busy="card.busy">
    <div class="files__row">
      <strong>Programs on the card</strong>
      <Button size="small" text label="New program" :disabled="card.busy" :aria-expanded="creating" @click="toggle_new" />
      <Button size="small" text label="Refresh" :disabled="card.busy" @click="refresh" />
      <label>Open a file from this computer
        <input type="file" :accept="PROGRAM_TYPES" data-testid="control-import" @change="choose" />
      </label>
      <label>Upload to the card
        <input type="file" accept=".gcode,.gc,.gco,.nc,.ngc,.g,.txt" data-testid="control-upload" :disabled="card.busy" @change="upload" />
      </label>
    </div>
    <form v-if="creating" class="files__row" @submit.prevent="begin">
      <input ref="filename" v-model.trim="new_name" aria-label="Program name" placeholder="Program.gcode" />
      <Button type="submit" size="small" label="Start draft" :disabled="card.busy || !new_name" />
      <Button type="button" size="small" text label="Cancel" @click="creating = false" />
    </form>
    <p class="files__samples">Examples
      <Button v-for="sample in samples_for(machine ?? '')" :key="sample.name" size="small" text :label="sample.label" :title="sample.text.split('\n')[0]" :disabled="card.busy" :data-testid="`add-${sample.name}`" @click="add_sample(sample)" />
    </p>
    <div v-if="card.replacement" class="files__row" role="alert">
      Replace {{ card.replacement.file.name }} on the card of {{ machine_name || board_id }}?
      <Button size="small" severity="secondary" label="Cancel" @click="card.replacement = null" />
      <Button size="small" severity="danger" label="Replace" :disabled="card.busy || dirty(card.replacement.file.name)" data-testid="control-replace" @click="programs.replace(board_id)" />
    </div>
    <p v-if="card.busy" role="status">Reading or writing the card…</p>
    <p v-else-if="card.error" role="alert" class="files__error" data-testid="control-files-error">{{ card.error }}</p>
    <p v-else-if="card.notice" role="status" data-testid="control-files-notice">{{ card.notice }}</p>
    <details v-if="recent.length > 0" class="files__recent" data-testid="control-recent">
      <summary>Recent programs</summary>
      <ul>
        <li v-for="entry in recent" :key="entry.name" class="files__row">
          <span>{{ entry.name }} <small>{{ machine_name }} · {{ entry.state }} · {{ entry.when }}</small></span>
          <Button v-if="entry.is_there" size="small" severity="secondary" label="Open" :disabled="card.busy" :aria-label="`Open recent ${entry.name}`" :data-testid="`recent-${entry.name}`" @click="edit(entry.name)" />
          <Button v-else size="small" text label="Remove from list" :aria-label="`Remove ${entry.name} from the list`" :data-testid="`forget-${entry.name}`" @click="recents.forget('programs', board_id, entry.name)" />
        </li>
      </ul>
    </details>
    <ul v-if="card.files.length > 0">
      <li v-for="file in card.files" :key="file.path" class="files__row">
        <span>{{ file.name }} <small v-if="dirty(file.name)">· unsaved draft</small></span>
        <a :href="download(file.name)" :download="file.name" :aria-label="`Download ${file.name}`">Download</a>
        <Button size="small" severity="secondary" label="Preview" :disabled="card.busy" :aria-label="`Preview ${file.name}`" :data-testid="`preview-${file.name}`" @click="show(file.name)" />
        <Button size="small" severity="secondary" label="Edit" :disabled="card.busy" :aria-label="`Edit ${file.name}`" :data-testid="`edit-${file.name}`" @click="edit(file.name)" />
        <Button size="small" label="Play" :disabled="!can_play || card.busy || is_starting || dirty(file.name) || !playable(file.name)" :aria-label="`Play ${file.name}`" :data-testid="`play-${file.name}`" @click="play(file.name)" />
        <Button size="small" severity="secondary" :disabled="card.busy || dirty(file.name)" :label="card.doomed?.name === file.name ? 'Really delete' : 'Delete'" :aria-label="`Delete ${file.name}`" :data-testid="`delete-${file.name}`" @click="remove(file.name)" />
      </li>
    </ul>
    <p v-else-if="!card.busy && !card.error && card.is_listed">No files in {{ GCODE_DIR }} yet.</p>
    <div v-if="drafts.length > 0" class="files__row" data-testid="control-drafts">
      <span>Local drafts, not on the card. Save or discard one before playing its file.</span>
      <Button v-for="draft in drafts" :key="draft.key" size="small" severity="secondary" :label="draft.name" :title="local_label(draft)" :disabled="card.busy" @click="open_draft(draft.key)" />
    </div>
    <ProgramEditor v-if="editing" ref="editor" :key="editing.key" :draft="editing" :busy="card.busy" :start_preview="spotlit === editing.key" @close="programs.close_editor(board_id)" @view_card="show(editing.name)" />
    <template v-if="card.preview && !is_resting">
      <p class="files__badge" data-testid="card-preview-kind">Card file · what Play runs</p>
      <small v-if="dirty(card.preview.name)">Your unsaved draft is not in this drawing.</small>
      <ToolpathPreview :key="card.preview.name" :name="card.preview.name" :text="card.preview.text" :can_locate="can_locate" @locate="line => editor?.locate(line)" />
    </template>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, inject, nextTick, onBeforeUnmount, ref, watch } from 'vue';

// Ours
import { use_services } from '../../services';
import { GCODE_DIR, use_workshop_programs } from '../../stores/workshop_programs';
import { use_workshop_recents } from '../../stores/workshop_recents';
import { play_line } from '../../workshop/control_commands';
import { desktop_surface } from '../../workshop/desktop_surface';
import { is_dirty, local_label } from '../../workshop/program_draft';
import { read_offer } from '../../workshop/program_import';
import { editor_text, same_name } from '../../workshop/program_text';
import { reveal } from '../../workshop/reveal';
import { samples_for } from '../../workshop/sample_programs';
import type { SampleProgram } from '../../workshop/sample_programs';
import ProgramEditor from './ProgramEditor.vue';
import ToolpathPreview from './ToolpathPreview.vue';

const PROGRAM_TYPES = '.gcode,.gc,.gco,.nc,.ngc';

const props = defineProps<{ board_id: string; can_play: boolean; is_connected: boolean; machine?: string; machine_name?: string }>();
const emit = defineEmits<{ play: [request: { line: string; name: string }]; note: [text: string] }>();
const sd = use_services().sd_cards;
const programs = use_workshop_programs();
const recents = use_workshop_recents();
const surface = inject(desktop_surface, null);
const card = computed(() => programs.card(props.board_id));
const editing = computed(() => card.value.drafts.get(card.value.editing ?? ''));
const drafts = computed(() => [...card.value.drafts.values()].filter(draft => is_dirty(draft) && draft.key !== card.value.editing));
const is_resting = computed(() => surface?.is_hidden.value === true);
const root = ref<HTMLElement | null>(null);
const editor = ref<InstanceType<typeof ProgramEditor> | null>(null);
const new_name = ref('');
const filename = ref<HTMLInputElement | null>(null);
const creating = ref(false);
/** The document that came in by a drop: its drawing opens with it. */
const spotlit = ref<string | null>(null);
const can_locate = computed(() => editing.value !== undefined && card.value.preview !== null
    && same_name(editing.value.name, card.value.preview.name) && editing.value.text === editor_text(card.value.preview.text));

const recent = computed(() => recents.recent('programs', props.board_id).map(entry => {
    const is_there = !card.value.is_listed || card.value.files.some(file => file.name === entry.id);
    return {
        name: entry.id, is_there, when: new Date(entry.at_ms).toLocaleString('sv-SE').slice(0, 16),
        state: !is_there ? 'No longer on card' : dirty(entry.id) ? 'Unsaved draft' : 'On the card',
    };
}));

/** Whether unsaved text exists for a card file. Only the copy on the card can be played. */
function dirty(name: string): boolean { return programs.dirty_draft(props.board_id, name) !== undefined; }
/** Avoid interpreting characters in a file name as firmware input. */
function playable(name: string): boolean { return !/[?]/.test(name) && [...name].every(character => character.charCodeAt(0) >= 32); }
/** The card download always contains the stored version. */
function download(name: string): string { return sd.download_url(props.board_id, `${GCODE_DIR}/${name}`); }

/** Start in the naming field without creating an empty file on the board. */
async function toggle_new(): Promise<void> {
    creating.value = !creating.value;
    await nextTick();
    filename.value?.focus();
}
/** The draft remains local until Save. */
function begin(): void {
    if (!programs.begin(props.board_id, new_name.value)) return;
    creating.value = false;
    new_name.value = '';
}

// A reconnect, a controller closing or another window taking the keys during a card read cancels the start, even on the same board.
let intent = 0;
const is_starting = ref(false);
watch(() => [props.board_id, props.can_play, props.is_connected, surface?.is_active.value] as const, () => { intent++; }, { flush: 'sync' });
onBeforeUnmount(() => { intent++; });

/** Checks the card once more and starts exactly the file the player saw. One press starts at most one job. */
async function play(name: string): Promise<void> {
    if (is_starting.value || !props.can_play || card.value.busy || dirty(name) || !playable(name)) return;
    const owner = ++intent;
    const id = props.board_id;
    const cancel = (): void => { intent++; };
    is_starting.value = true;
    window.addEventListener('blur', cancel);
    document.addEventListener('visibilitychange', cancel);
    try {
        if (await programs.check_play(id, name) === null) return;
        if (owner !== intent || document.hidden || !props.can_play || dirty(name)) {
            programs.card(id).notice = 'Play cancelled while checking the card.';
            return;
        }
        emit('play', { line: play_line(`/sd/${GCODE_DIR}/${name}`), name });
    } finally {
        is_starting.value = false;
        window.removeEventListener('blur', cancel);
        document.removeEventListener('visibilitychange', cancel);
    }
}
/** Refresh just this board. */
async function refresh(): Promise<void> { await programs.refresh(props.board_id); }
/** A second click hides the drawing. */
async function show(name: string): Promise<void> {
    if (card.value.preview?.name === name) { card.value.preview = null; return; }
    await programs.open(props.board_id, { name, edit: false });
}
/** Open an existing draft or read a file for the first time. */
async function edit(name: string): Promise<void> {
    if (editing.value?.name === name) { editor.value?.focus(); return; }
    await programs.open(props.board_id, { name, edit: true });
}
/** Opens unsaved text and compares it with the card. */
async function open_draft(key: string): Promise<void> { await programs.open_draft(props.board_id, key); }
/** The chosen files of a picker. The field is released at once so that the same file can be chosen again. */
function taken_files(event: Event): File[] {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    return files;
}
/** The keyboard road of a drop: the same checks, the same local draft. */
async function choose(event: Event): Promise<void> {
    const files = taken_files(event);
    if (files.length === 0) return;
    const board_id = props.board_id;
    const result = await read_offer({ files, has_folder: false });
    if (!result.is_ok) { programs.card(board_id).error = result.message; return; }
    spotlit.value = programs.import_program({ board_id, name: result.name, raw: result.raw, source: 'dropped' }).key;
}
/** Puts a file of any size on the card as it is. */
async function upload(event: Event): Promise<void> {
    const file = taken_files(event)[0];
    if (file !== undefined) await programs.upload(props.board_id, file);
}
/** Samples use the same collision policy as uploads. */
async function add_sample(sample: SampleProgram): Promise<void> {
    await programs.upload(props.board_id, new File([sample.text], sample.name, { type: 'text/plain' }));
}
/** The second press on the same file deletes the version the first one saw. */
async function remove(name: string): Promise<void> {
    if (card.value.doomed?.name === name) await programs.remove(props.board_id);
    else await programs.doom(props.board_id, name);
}
watch(() => props.board_id, () => {
    creating.value = false;
    new_name.value = '';
    void recents.load();
    void refresh();
}, { immediate: true });
watch(() => props.is_connected, connected => { if (connected) void refresh(); });
watch(() => card.value.error || card.value.notice, text => { if (text) emit('note', text); });
watch(() => programs.spotlight, async key => {
    if (key === null || !card.value.drafts.has(key)) return;
    programs.spotlight = null;
    spotlit.value = key;
    await nextTick();
    reveal(root.value, true);
}, { immediate: true, flush: 'post' });
</script>

<style scoped>
.files ul { list-style: none; margin: 0.3rem 0 0; padding: 0; display: grid; gap: 0.25rem; }
.files__row { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.files__row span { margin-right: auto; overflow-wrap: anywhere; }
.files p { margin: 0.3rem 0 0; }
.files__error { color: #ffbc9b; }
.files__badge { font-weight: 600; color: #ffb74d; }
.files__recent summary { cursor: pointer; }
.files input:not([type=file]) { background: #14161a; color: inherit; border: 1px solid #444a55; border-radius: 6px; padding: 0.5rem; font-family: monospace; }
</style>
