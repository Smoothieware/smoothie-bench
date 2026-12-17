<template>
  <section class="editor" data-testid="control-editor" :aria-label="`Editing ${draft.name}`">
    <p class="editor__status" data-testid="control-editor-status">
      <strong>{{ draft.name }}</strong>
      <span>{{ source_label(draft) }}</span>
      <span role="status" :data-state="draft.local">{{ local_label(draft) }}</span>
    </p>
    <div v-if="conflict !== null" ref="conflict_box" class="editor__conflict" role="alert" data-testid="control-conflict">
      <span>{{ conflict }}</span>
      <Button v-if="!is_detached && draft.conflict !== 'missing'" size="small" severity="secondary" label="View card" data-testid="control-conflict-view" @click="emit('view_card')" />
      <Button size="small" severity="secondary" label="Download" @click="download_draft(draft)" />
    </div>
    <p v-if="is_mixed" class="editor__note" role="status" data-testid="control-mixed">
      This file mixes line endings. Saving the edited text writes plain LF endings.
      <button type="button" @click="download_original(draft)">Download the untouched original</button>
      <button type="button" @click="is_mixed_seen = true">Got it</button>
    </p>
    <p v-if="is_first_lost" class="editor__conflict" role="status" data-testid="control-mark">
      This file starts with an invisible byte order mark, which makes the board ignore the first command. Put a comment line such as “; start” above it.
    </p>
    <textarea
      ref="field" rows="10" spellcheck="false" :aria-label="`Program text of ${draft.name}`" :value="draft.text" data-testid="control-editor-text"
      @input="programs.edit(draft, ($event.target as HTMLTextAreaElement).value)" @select="keep_place" @keyup="keep_place" @click="keep_place" @scroll.passive="keep_place"
      @keydown.ctrl.s.prevent.stop="save" @keydown.meta.s.prevent.stop="save"
    />
    <div class="editor__row">
      <Button v-if="!is_detached" size="small" label="Save" :disabled="busy || !dirty" data-testid="control-editor-save" @click="save" />
      <Button size="small" severity="secondary" label="Download draft" data-testid="control-editor-download" @click="download_draft(draft)" />
      <Button size="small" severity="secondary" :label="is_previewing ? 'Hide preview' : 'Preview draft'" data-testid="control-editor-preview" @click="is_previewing = !is_previewing" />
      <Button size="small" severity="secondary" label="Close editor" data-testid="control-editor-close" @click="emit('close')" />
      <Button v-if="dirty" size="small" text :label="is_discarding ? 'Really discard?' : 'Discard draft'" :disabled="busy" data-testid="control-editor-discard" @click="discard" />
    </div>
    <form v-if="!is_detached" class="editor__row" @submit.prevent="save_copy">
      <input v-model.trim="copy_name" aria-label="New program name" data-testid="control-copy-name" :placeholder="suggestion" />
      <Button type="submit" size="small" severity="secondary" label="Save a copy" :disabled="busy" data-testid="control-copy" />
      <small v-if="copy_problem !== null" role="alert">{{ copy_problem }}</small>
    </form>
    <template v-if="is_previewing && !is_resting">
      <p class="editor__badge" data-testid="preview-kind">Local draft · not what Play runs</p>
      <ToolpathPreview :name="draft.name" :text="preview_text" :can_locate="preview_text === draft.text" @locate="locate" />
    </template>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import { use_workshop_programs } from '../../stores/workshop_programs';
import { desktop_surface } from '../../workshop/desktop_surface';
import { download_draft, download_original } from '../../workshop/download_draft';
import { conflict_text, is_dirty, local_label, raw_text, source_label } from '../../workshop/program_draft';
import type { ProgramDraft } from '../../workshop/program_draft';
import { editor_text, file_text, free_name, loses_first_command, name_problem, program_format } from '../../workshop/program_text';
import { reveal } from '../../workshop/reveal';
import ToolpathPreview from './ToolpathPreview.vue';

/** Quiet time after a keystroke before the drawing follows the text. */
const PREVIEW_DELAY_MS = 500;

/** The text editor of one program document. It is keyed by the document, so each keeps its own caret and place. */
interface Props {
    draft: ProgramDraft;
    /** The card is being read or written. Typing goes on. */
    busy: boolean;
    /** The document has no card it can be saved to here: no machine, or one this laptop does not control now. */
    is_detached?: boolean;
    start_preview?: boolean;
}
const props = defineProps<Props>();
const emit = defineEmits<{ close: []; view_card: [] }>();
const programs = use_workshop_programs();
const surface = inject(desktop_surface, null);
const field = ref<HTMLTextAreaElement | null>(null);
const conflict_box = ref<HTMLElement | null>(null);
const is_previewing = ref(props.start_preview === true);
const preview_text = ref(props.draft.text);
const is_resting = computed(() => surface?.is_hidden.value === true);
const is_discarding = ref(false);
const is_mixed_seen = ref(false);
const copy_name = ref('');
const copy_problem = ref<string | null>(null);

const dirty = computed(() => is_dirty(props.draft));
const conflict = computed(() => conflict_text(props.draft));
const suggestion = computed(() => free_name(props.draft.name, programs.taken_names(props.draft.board_id)));
const is_mixed = computed(() => {
    const raw = raw_text(props.draft);
    return !is_mixed_seen.value && raw !== null && program_format(raw).line_ending === 'mixed' && props.draft.text !== editor_text(raw);
});
const is_first_lost = computed(() => loses_first_command(file_text(props.draft.text, raw_text(props.draft))));

/** Remembers the caret and the scrolled place with the document. */
function keep_place(): void {
    const input = field.value;
    if (input === null) return;
    const { draft } = props;
    draft.caret = [input.selectionStart, input.selectionEnd];
    draft.scroll = input.scrollTop;
}
/** Takes the keys to the place the player left. */
function focus(): void {
    const input = field.value;
    if (input === null) return;
    const { caret, scroll } = props.draft;
    input.focus({ preventScroll: true });
    input.setSelectionRange(caret[0], caret[1]);
    input.scrollTop = scroll;
}
defineExpose({ focus, locate: (line: number): void => locate(line) });

/** Selects a source line and brings it into view. */
function locate(line: number): void {
    const input = field.value;
    if (input === null) return;
    const lines = input.value.split('\n');
    const start = lines.slice(0, line - 1).reduce((total, row) => total + row.length + 1, 0);
    input.focus({ preventScroll: true });
    input.setSelectionRange(start, start + (lines[line - 1]?.length ?? 0));
    input.scrollTop = Math.max(0, (line - 1) * input.scrollHeight / lines.length - input.clientHeight / 2);
    reveal(input);
    keep_place();
}

/** Writes the document to its card file. */
function save(): void {
    if (props.is_detached === true || props.busy || !dirty.value) return;
    void programs.save(props.draft.board_id, props.draft.key);
}
/** Writes the document under another name; the file it came from stays as it is. */
async function save_copy(): Promise<void> {
    const name = copy_name.value === '' ? suggestion.value : copy_name.value;
    copy_problem.value = name_problem(name);
    if (copy_problem.value !== null || props.busy) return;
    if (await programs.save_copy(props.draft.board_id, props.draft.key, name)) copy_name.value = '';
}
/** The second press drops the text for good. */
function discard(): void {
    if (!is_discarding.value) { is_discarding.value = true; return; }
    void programs.discard(props.draft.board_id, props.draft.key);
}

// Save is below a long text, the reason it was refused above it.
watch(conflict, text => { if (text !== null) void nextTick(() => reveal(conflict_box.value)); });

// The word that this document came in by a drop can arrive after the editor is already there.
watch(() => props.start_preview, start => { if (start === true) is_previewing.value = true; });

let preview_timer: ReturnType<typeof setTimeout> | null = null;
watch(() => props.draft.text, text => {
    is_discarding.value = false;
    if (preview_timer !== null) clearTimeout(preview_timer);
    preview_timer = setTimeout(() => { preview_text.value = text; }, PREVIEW_DELAY_MS);
});
onMounted(() => { void nextTick(focus); });
onBeforeUnmount(() => { if (preview_timer !== null) clearTimeout(preview_timer); });
</script>

<style scoped>
.editor { display: grid; gap: 0.45rem; margin-top: 0.4rem; min-width: 0; }
.editor p { margin: 0; }
.editor__status { display: flex; flex-wrap: wrap; gap: 0.15rem 0.8rem; }
.editor__status strong { overflow-wrap: anywhere; }
.editor__status [data-state=failed], .editor__conflict { color: #ffbc9b; }
.editor__conflict, .editor__row { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.editor__conflict { border-left: 4px solid #ffbc9b; padding-left: 0.6rem; }
.editor__note button { background: transparent; border: 0; padding: 0 0.3rem; color: inherit; font: inherit; text-decoration: underline; cursor: pointer; }
.editor__badge { font-weight: 600; color: #74f6d5; }
.editor textarea, .editor input { background: #14161a; color: inherit; border: 1px solid #444a55; border-radius: 6px; padding: 0.5rem; font-family: monospace; min-width: 0; }
.editor textarea { width: 100%; resize: vertical; }
</style>
