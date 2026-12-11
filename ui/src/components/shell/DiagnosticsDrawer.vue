<template>
  <div class="diagnostics-trigger">
    <button ref="trigger" type="button" aria-haspopup="dialog" @click="open">Diagnostics</button>
    <dialog ref="dialog" class="diagnostics" aria-labelledby="diagnostics-heading" @close="close">
      <header class="diagnostics__header">
        <h2 id="diagnostics-heading">Diagnostics</h2>
        <button type="button" autofocus @click="dialog?.close()">Close</button>
      </header>
      <dl>
        <dt>Tiles queued or loading</dt><dd>{{ queued_tiles }}</dd>
        <dt>Rejected response shapes</dt><dd>{{ sample.schema_mismatches }}</dd>
        <dt>Geometry buffers</dt>
        <dd>{{ sample.gpu_bytes === null ? 'No viewport measurement' : `About ${(sample.gpu_bytes / 1048576).toFixed(1)} MiB` }}</dd>
        <dt>Viewport frame interval</dt><dd>{{ frame_average }}</dd>
        <dt>Tile worker decode</dt><dd>{{ worker_average }}</dd>
      </dl>
      <div v-if="sample.frames_ms.length > 0" class="diagnostics__graph" aria-hidden="true">
        <span v-for="(ms, index) in sample.frames_ms" :key="index" :style="{ height: `${Math.min(100, ms * 2)}%` }" />
      </div>
      <details v-if="sample.topics.length > 0">
        <summary>WebSocket subscription rates</summary>
        <table>
          <thead><tr><th scope="col">Topic</th><th scope="col">Messages/s</th><th scope="col">Dropped</th></tr></thead>
          <tbody><tr v-for="row in sample.topics" :key="row.id"><td>{{ row.topic }} · {{ row.id }}</td><td>{{ row.rate.toFixed(1) }}</td><td>{{ row.dropped }}</td></tr></tbody>
        </table>
      </details>
      <details>
        <summary>Client events ({{ sample.entries.length }})</summary>
        <ol class="diagnostics__log">
          <li v-for="(row, index) in recent_events" :key="`${row.at_ms}-${index}`">
            <details>
              <summary>{{ format_date(row.at_ms) }} · {{ row.kind }} · {{ row.label }}</summary>
              <pre>{{ row.detail }}</pre>
            </details>
          </li>
        </ol>
      </details>
      <DiagnosticTileInspector v-if="is_open" />
      <div class="diagnostics__actions">
        <button type="button" :disabled="is_collecting" @click="void collect()">Collect bug report</button>
        <button v-if="report" type="button" @click="void copy_report()">Copy bug report</button>
      </div>
      <p v-if="message" role="status">{{ message }}</p>
      <details v-if="report">
        <summary>Server readbacks and report data</summary>
        <textarea readonly aria-label="Bug report data" :value="report" rows="12" />
      </details>
    </dialog>
  </div>
</template>

<script setup lang="ts">
// External
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';

// Ours
import { use_services } from '../../services';
import { collect_diagnostic_report } from '../../services/diagnostic_report';
import type { DiagnosticsService } from '../../services/diagnostics_service';
import { use_boards_store } from '../../stores/boards';
import { use_warnings_store } from '../../stores/warnings';
import { use_workpiece_store } from '../../stores/workpiece';
import DiagnosticTileInspector from './DiagnosticTileInspector.vue';

const props = defineProps<{ diagnostics: DiagnosticsService }>();
const services = use_services();
const boards = use_boards_store();
const warnings = use_warnings_store();
const workpiece = use_workpiece_store();
const trigger = ref<HTMLButtonElement | null>(null);
const dialog = ref<HTMLDialogElement | null>(null);
const sample = shallowRef(props.diagnostics.snapshot());
const queued_tiles = ref(0);
const report = ref('');
const message = ref('');
const is_collecting = ref(false);
const is_open = ref(false);
const recent_events = computed(() => sample.value.entries.slice(-50).reverse());
const frame_average = computed(() => average(sample.value.frames_ms));
const worker_average = computed(() => average(sample.value.worker_decodes_ms));
let timer: ReturnType<typeof setInterval> | null = null;
let collection: AbortController | null = null;
let previous_focus: HTMLElement | null = null;

/** Formats timings, which can be absent while the corresponding component is idle. */
function average(milliseconds: readonly number[]): string {
    return milliseconds.length === 0 ? 'No samples' : `${(milliseconds.reduce((sum, duration) => sum + duration, 0) / milliseconds.length).toFixed(2)} ms average`;
}

/** Uses the native dialog for modal focus and Escape handling. */
function open(): void {
    if (dialog.value === null || dialog.value.open) return;
    previous_focus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    refresh();
    dialog.value.showModal();
    is_open.value = true;
    timer = setInterval(refresh, 1000);
}

/** Reads the current service buffers on a slow clock while visible. */
function refresh(): void {
    sample.value = props.diagnostics.snapshot();
    queued_tiles.value = workpiece.queued_count();
}

/** Stops drawer work and returns keyboard focus to its entry point. */
function close(): void {
    if (timer !== null) clearInterval(timer);
    timer = null;
    collection?.abort();
    collection = null;
    is_collecting.value = false;
    is_open.value = false;
    const focus = previous_focus?.isConnected ? previous_focus : trigger.value;
    focus?.focus();
    previous_focus = null;
}

/** Opens diagnostics from the app's documented keyboard shortcut. */
function on_shortcut(event: KeyboardEvent): void {
    if (!event.ctrlKey || !event.shiftKey || event.altKey || event.key.toLowerCase() !== 'd') return;
    event.preventDefault();
    open();
}

/** Formats timestamps in the local UI timezone. */
function format_date(at_ms: number): string {
    return new Date(at_ms).toLocaleTimeString('en-GB');
}

/** Collects readbacks only on request and keeps the result for review before copying. */
async function collect(): Promise<void> {
    if (collection !== null) return;
    const current = new AbortController();
    collection = current;
    is_collecting.value = true;
    message.value = 'Collecting bug report…';
    try {
        const data = await collect_diagnostic_report({
            services, diagnostics: props.diagnostics, boards: boards.boards,
            warnings: warnings.history, signal: current.signal,
        });
        if (collection !== current) return;
        report.value = JSON.stringify(data, null, 2);
        message.value = 'Bug report ready to review and copy.';
    } catch (error: unknown) {
        if (collection === current) message.value = `Could not collect the bug report. ${String(error)}`;
    } finally {
        if (collection === current) {
            collection = null;
            is_collecting.value = false;
        }
    }
}

/** Copies the reviewed report locally through the clipboard. */
async function copy_report(): Promise<void> {
    try {
        await navigator.clipboard.writeText(report.value);
        message.value = 'Bug report copied.';
    } catch {
        message.value = 'Clipboard unavailable. Select and copy the report data below.';
    }
}

onMounted(() => window.addEventListener('keydown', on_shortcut));
onBeforeUnmount(() => {
    window.removeEventListener('keydown', on_shortcut);
    close();
});
</script>

<style scoped>
.diagnostics-trigger button { color: inherit; background: #252b34; border: 1px solid #536274; border-radius: 0.25rem; padding: 0.25rem 0.45rem; }
.diagnostics-trigger button:enabled { cursor: pointer; }
.diagnostics { color: #e4e9ef; background: #191d23; border: 1px solid #586674; border-radius: 0.4rem; width: min(60rem, calc(100vw - 3rem)); max-height: 85dvh; }
.diagnostics::backdrop { background: #000a; }
.diagnostics__header, .diagnostics__actions { display: flex; justify-content: space-between; gap: 1rem; align-items: center; }
.diagnostics__header h2 { margin: 0; }
.diagnostics dl { display: grid; grid-template-columns: max-content 1fr; gap: 0.3rem 0.8rem; }
.diagnostics dd { margin: 0; }
.diagnostics table { border-spacing: 0.5rem 0.2rem; }
.diagnostics th { text-align: left; }
.diagnostics summary { cursor: pointer; padding: 0.25rem 0; }
.diagnostics__graph { display: flex; height: 3rem; align-items: end; gap: 1px; border-bottom: 1px solid #586674; }
.diagnostics__graph span { flex: 1; background: #9cc7ff; min-height: 1px; }
.diagnostics__log { max-height: 18rem; overflow: auto; margin: 0; }
.diagnostics pre { white-space: pre-wrap; overflow-wrap: anywhere; }
.diagnostics textarea { width: 100%; color: inherit; background: #111316; box-sizing: border-box; }
.diagnostics__actions { justify-content: start; margin-block: 0.7rem; }
</style>
