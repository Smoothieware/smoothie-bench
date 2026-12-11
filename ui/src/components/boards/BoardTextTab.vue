<template>
  <section class="text" :data-testid="`text-${file}`">
    <p v-if="file === 'simulation_ini'">
      Only the [thermal] section is allowed. It configures the firmware's synthetic heater model for each temperature control.
    </p>
    <div class="text__bar">
      <Button label="Save to the board" :disabled="!store.is_dirty || store.is_busy" data-testid="text-save" @click="void store.save()" />
      <Button severity="secondary" outlined label="Discard edits" :disabled="!store.is_dirty" @click="void store.discard()" />
      <Button severity="secondary" outlined label="Compare with the machine" data-testid="text-generate" @click="void generate(false)" />
      <a v-if="store.view" :href="services.sd_cards.download_url(board_id, name)" :download="name">Download the card's file</a>
      <span v-if="store.is_dirty" data-testid="text-dirty">Unsaved edits</span>
    </div>
    <p v-if="store.message" role="status" data-testid="text-message">{{ store.message }}</p>
    <p v-if="store.view && !store.view.is_loaded_by_firmware">The running firmware uses an older version of this file.</p>
    <p v-if="store.restart_needed"><Button size="small" label="Restart the board" @click="void store.restart()" /></p>

    <div v-if="store.disk" role="alert" class="text__panel" data-testid="text-stale">
      <p>The file on the card changed while you were editing it. Lines marked - are only on the card, lines marked + only in your text.</p>
      <DiffText :lines="line_diff(store.disk.text, store.text)" />
      <div class="text__bar">
        <Button label="Keep mine and overwrite" @click="void store.keep_mine()" />
        <Button severity="secondary" label="Take the file on the card" @click="void store.take_theirs()" />
      </div>
    </div>
    <div v-if="store.generated" class="text__panel" data-testid="text-generated">
      <p v-if="store.generated.unified_diff_against_current === ''">The card's file already matches the machine.</p>
      <template v-else>
        <p>What writing the file from the machine would change on the card (your unsaved edits would be dropped):</p>
        <pre>{{ store.generated.unified_diff_against_current }}</pre>
        <Button label="Write it" severity="danger" @click="void generate(true)" />
      </template>
      <Button severity="secondary" label="Close" @click="store.generated = null" />
    </div>

    <nav v-if="outline.length > 1" class="text__bar" aria-label="Sections" data-testid="text-outline">
      <Button v-for="section in outline" :key="section.line" size="small" text :label="section.name" @click="editor?.go_to(section.line)" />
    </nav>
    <CodeEditor
      v-if="store.view" ref="editor" :text="store.text" :label="name" :marked_lines="marked"
      @change="store.edit" @save="void store.save()"
    />
    <ul v-if="problems.length > 0" class="text__problems" data-testid="text-problems">
      <li v-for="(problem, index) in problems" :key="index">
        <Button v-if="problem.line" size="small" text :label="`Line ${problem.line}`" @click="editor?.go_to(problem.line)" />
        {{ problem.severity }} {{ problem.code }}: {{ problem.message }}
      </li>
    </ul>
    <ul v-if="fixable.length > 0" class="text__problems" data-testid="text-fixes">
      <li v-for="finding in fixable" :key="finding.finding_id">
        {{ finding.title }}:
        <Button
          v-for="(suggestion, index) in finding.suggestions" :key="index" size="small" text :disabled="store.is_dirty"
          :label="'description' in suggestion ? suggestion.description : 'Restart the board'" :data-testid="`tab-fix-${finding.code}-${index}`"
          @click="void fix(finding, index)"
        />
      </li>
    </ul>
    <CompatibilityDialogs />
    <p v-if="file === 'config' && findings > 0">
      <RouterLink :to="{ path: '/configuration/board-config', query: { board: board_id } }" @click="library.activate(machine_id)">
        Fix the findings in the machine builder
      </RouterLink>
    </p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import type { Finding } from '@shared-types/generated';
import { computed, onBeforeUnmount, useTemplateRef, watch } from 'vue';
import { RouterLink, useRoute } from 'vue-router';

// Ours
import { line_diff } from '../../format/line_diff';
import { use_services } from '../../services';
import { use_board_text_store } from '../../stores/board_text';
import { use_compatibility_store } from '../../stores/compatibility';
import type { CardFile } from '../../stores/compatibility';
import { use_definition_editor_store } from '../../stores/definition_editor';
import CompatibilityDialogs from '../configuration/compatibility/CompatibilityDialogs.vue';
import { use_definition_library_store } from '../../stores/definition_library';
import CodeEditor from '../common/CodeEditor.vue';
import DiffText from '../common/DiffText.vue';

/** One of a board's two settings files, edited and saved to its card. */
const props = defineProps<{ board_id: string; machine_id: string; file: CardFile }>();
const services = use_services();
const store = use_board_text_store();
const library = use_definition_library_store();
const route = useRoute();
const editor = useTemplateRef<InstanceType<typeof CodeEditor>>('editor');
const name = computed(() => props.file === 'config' ? 'config.ini' : 'simulation.ini');
const finding_lines = computed(() => (store.report?.findings ?? []).flatMap(finding =>
    finding.config_location?.file === name.value && finding.config_location.line !== null
        ? [{ line: finding.config_location.line, severity: finding.severity, code: finding.code, message: finding.message }] : []));
const findings = computed(() => store.report?.findings.length ?? 0);
/** The server refuses these on save; each is shown on its own line before that. */
const refused_sections = computed(() => props.file === 'config' ? [] : outline.value.filter(section => section.name !== 'thermal')
    .map(section => ({ line: section.line, severity: 'error' as const, code: 'section_not_allowed', message: `[${section.name}] is not allowed in simulation.ini` })));
const problems = computed(() => [...refused_sections.value, ...store.diagnostics, ...finding_lines.value]);
const fixable = computed(() => (store.report?.findings ?? []).filter(finding => finding.suggestions.length > 0));
const outline = computed(() => store.text.split('\n').flatMap((line, index) => {
    const section = /^\s*\[([^\]]+)\]/.exec(line);
    return section ? [{ name: section[1]!, line: index + 1 }] : [];
}));
const compatibility = use_compatibility_store();
const machine_editor = use_definition_editor_store();

/** Shows what a suggestion would change, with the same popup as the machine builder. */
async function fix(finding: Finding, index: number): Promise<void> {
    await machine_editor.load(props.machine_id);
    await compatibility.refresh(props.machine_id);
    await compatibility.select_board(props.board_id);
    await compatibility.follow(finding, index);
}

// A fix writes the card: read the file again once its popup closes.
watch(() => compatibility.proposal, (open, before) => {
    if (open === null && before !== null && !store.is_dirty) void store.open(props.board_id, props.file);
});
const marked = computed(() => problems.value.map(item => item.line));

/** Compares with, or writes, the file made from the board's machine. */
async function generate(write: boolean): Promise<void> {
    const machine = await services.definitions.get(props.machine_id);
    if (machine.is_ok) await store.generate(machine.value.definition, write);
    else store.message = machine.error.message;
}

watch(() => [props.board_id, props.file] as const, async ([board_id, file]) => {
    await store.open(board_id, file);
    const line = Number(route.query.line);
    if (line > 0) editor.value?.go_to(line);
}, { immediate: true });
onBeforeUnmount(() => store.flush());
</script>

<style scoped>
.text__bar { display: flex; flex-wrap: wrap; gap: 0.75rem; align-items: center; margin: 0.5rem 0; }
.text__panel { border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.75rem; margin-bottom: 0.75rem; }
.text__panel pre { max-height: 16rem; overflow: auto; }
.text__problems { list-style: none; padding: 0; }
a { color: var(--p-primary-color); }
</style>
