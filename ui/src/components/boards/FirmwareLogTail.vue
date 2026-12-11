<template>
  <section class="log" data-testid="firmware-log">
    <div class="log__bar">
      <InputText v-model="filter" placeholder="Filter" aria-label="Filter the log" size="small" />
      <label><ToggleSwitch v-model="is_following" input-id="log-follow" /> Follow</label>
      <Button size="small" outlined label="Copy all" @click="copy" />
    </div>
    <p v-if="last_exit" data-testid="log-last-exit">Last exit: {{ last_exit }}</p>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-if="dropped > 1">Lines before number {{ dropped }} are no longer kept.</p>
    <pre ref="box" class="log__lines" tabindex="0" @scroll="on_scroll"><span
      v-for="line in shown" :key="line.seq" :class="{ 'log__trouble': is_trouble(line.text) }">{{ line.at.slice(11, 19) }} {{ line.text }}
</span></pre>
    <p v-if="shown.length === 0">No lines{{ filter ? ' match the filter' : ' yet' }}.</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import ToggleSwitch from 'primevue/toggleswitch';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { FirmwareLogLine } from '@shared-types/generated';

// Ours
import { filtered_lines, has_log_restarted, is_trouble, LOG_LIMIT, merge_lines } from '../../format/board_log';
import { use_services } from '../../services';

/** The board firmware's messages, live while this is shown. */
const props = defineProps<{ board_id: string; last_exit?: string | null }>();
const services = use_services();
const lines = shallowRef<FirmwareLogLine[]>([]);
const dropped = ref(0);
const filter = ref('');
const is_following = ref(true);
const error = ref<string | null>(null);
const box = useTemplateRef<HTMLPreElement>('box');
const shown = computed(() => filtered_lines(lines.value, filter.value));
let unsubscribe: (() => void) | null = null;
let unsubscribe_state: (() => void) | null = null;
const lifetime = new AbortController();
let read_revision = 0;

/** Scrolling away from the end stops following. */
function on_scroll(): void {
    const element = box.value;
    if (element) is_following.value = element.scrollHeight - element.scrollTop - element.clientHeight < 8;
}

/** Copies the kept lines. */
function copy(): void {
    void navigator.clipboard?.writeText(lines.value.map(line => `${line.at} ${line.text}`).join('\n')).catch(() => undefined);
}

// Side effect only: keep the end in view while following.
watch([shown, is_following], async () => {
    await nextTick();
    if (is_following.value && box.value) box.value.scrollTop = box.value.scrollHeight;
});

/** Recovers missing lines from the HTTP cursor and merges them with retained live lines. */
async function load_log(since_seq?: number): Promise<void> {
    const revision = ++read_revision;
    const result = await services.boards.log(props.board_id, { lines: LOG_LIMIT, since_seq, signal: lifetime.signal });
    if (lifetime.signal.aborted || revision !== read_revision) return;
    if (result.is_ok) {
        add_lines(result.value.items, result.value.dropped_before_seq);
        error.value = null;
    } else error.value = result.error.message;
}

/** Combines a log readback with live lines, starting a fresh history after a firmware restart. */
function add_lines(incoming: FirmwareLogLine[], dropped_before_seq: number): void {
    if (has_log_restarted(incoming, lines.value)) return;
    if (has_log_restarted(lines.value, incoming)) {
        read_revision += 1;
        lines.value = [];
        dropped.value = 0;
    }
    lines.value = merge_lines(lines.value, incoming);
    dropped.value = Math.max(dropped.value, dropped_before_seq);
}

onMounted(() => {
    services.ws.connect();
    unsubscribe = services.ws.subscribe({ kind: 'board_log', board_id: props.board_id }, {
        on_board_log: message => add_lines(message.lines, message.dropped_before_seq ?? 0),
        on_gap: gap => { void load_log(gap.reason === 'reset' ? undefined : lines.value.at(-1)?.seq); },
    });
    let has_opened = services.ws.connection_state === 'open';
    unsubscribe_state = services.ws.on_state(state => {
        if (state !== 'open') return;
        if (has_opened) void load_log();
        has_opened = true;
    });
    void load_log();
});
onBeforeUnmount(() => {
    lifetime.abort();
    unsubscribe?.();
    unsubscribe_state?.();
});
</script>

<style scoped>
.log__bar { display: flex; flex-wrap: wrap; gap: 1rem; align-items: center; }
.log__lines { height: 24rem; overflow: auto; border: 1px solid var(--p-content-border-color); border-radius: 6px; padding: 0.5rem; white-space: pre-wrap; }
.log__trouble { color: var(--p-red-400); }
</style>
