<template>
  <div class="console">
    <div class="console__row" role="group" aria-label="Realtime characters">
      <Button size="small" severity="secondary" label="Status ?" :disabled="!is_connected" data-testid="console-status" @click="ask_status" />
      <Button size="small" severity="secondary" label="Stop jog ^Y" :disabled="!is_connected || is_halted" data-testid="console-stop-jog" @click="send(STOP_JOG)" />
      <label><input v-model="is_quiet" type="checkbox" data-testid="console-quiet" /> Hide "ok"</label>
    </div>
    <form class="console__send" @submit.prevent="submit">
      <InputText v-model="line" aria-label="G-code line" placeholder="G0 X10 Y10" autocomplete="off" data-testid="control-input" @keydown="on_key" @compositionstart="is_composing = true" @compositionend="is_composing = false" />
      <Button type="submit" label="Send" :disabled="!is_connected" data-testid="control-send" />
    </form>
    <p v-if="refusal !== ''" class="console__refusal" role="alert" data-testid="control-refusal">{{ refusal }}</p>
    <pre ref="pane" class="console__log" tabindex="0" aria-label="Console output" data-testid="control-console" @scroll.passive="on_scroll">{{ shown.join('\n') }}</pre>
    <button v-if="kept !== null" type="button" class="console__newer" data-testid="control-newer" @click="follow">{{ newer === 0 ? 'Back to the latest' : `${newer} newer ${newer === 1 ? 'reply' : 'replies'}` }}</button>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';

// Ours
import { console_history_of, without_acknowledgements } from '../../workshop/console_history';
import { STATUS, STOP_JOG } from '../../workshop/control_commands';
import type { SendResult } from '../../workshop/link_diagnosis';

/** Distance from the end that still counts as being at the end, px. */
const END_PX = 8;

/** The console of the control program. */
interface Props {
    board_id: string;
    log: readonly string[];
    /** Replies received so far; the log itself forgets old ones. */
    reply_count: number;
    is_connected: boolean;
    is_halted: boolean;
    status_text: string;
    /** Hands a line to the board and says what became of it. */
    send: (line: string) => SendResult;
}
const props = defineProps<Props>();
const history = computed(() => console_history_of(props.board_id));
const line = ref(history.value.left);
const refusal = ref('');
const is_quiet = ref(false);
const is_composing = ref(false);
const asked = ref(false);
const pane = ref<HTMLElement | null>(null);
/** The output as it was when the reader scrolled away from its end; it holds still until they come back. */
const kept = ref<{ log: readonly string[]; reply_count: number } | null>(null);
const newer = computed(() => kept.value === null ? 0 : props.reply_count - kept.value.reply_count);
const shown = computed(() => {
    const log = kept.value?.log ?? props.log;
    const lines = is_quiet.value ? without_acknowledgements(log) : [...log];
    return asked.value ? [...lines, props.status_text] : lines;
});

/** Status replies are read continuously and kept out of the log; this shows the latest one. */
function ask_status(): void { asked.value = true; props.send(STATUS); }

/** Sends the typed line once. A refused line stays in the field and out of the history. */
function submit(): void {
    const text = line.value.trim();
    if (text === '' || is_composing.value) return;
    const result = props.send(text);
    if (result.kind !== 'accepted') { refusal.value = result.reason; return; }
    refusal.value = '';
    asked.value = false;
    history.value.add(text);
    line.value = '';
    follow();
}
/** Up and Down walk the accepted lines, Escape returns to the unfinished one. */
function on_key(event: KeyboardEvent): void {
    if (event.isComposing || is_composing.value || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    // A browser ignores Enter while the Send button is disabled; the player still needs to hear why nothing went out.
    if (event.key === 'Enter') { event.preventDefault(); submit(); return; }
    const input = event.target as HTMLInputElement;
    const steps: Partial<Record<string, 1 | -1>> = { ArrowUp: -1, ArrowDown: 1 };
    const step = steps[event.key];
    if (step === undefined && event.key !== 'Escape') return;
    const entry = step === undefined ? history.value.leave() : history.value.walk(step, { text: line.value, caret: input.selectionStart ?? line.value.length });
    // Escape outside a walk keeps its meaning for the window around.
    if (step === undefined && entry === null) return;
    event.preventDefault();
    event.stopPropagation();
    if (entry === null) return;
    line.value = entry.text;
    void nextTick(() => input.setSelectionRange(entry.caret, entry.caret));
}
/** Scrolling away from the end holds the output still; scrolling back follows it again. */
function on_scroll(): void {
    const box = pane.value;
    if (box === null) return;
    const is_at_end = box.scrollHeight - box.scrollTop - box.clientHeight <= END_PX;
    if (is_at_end) kept.value = null;
    else kept.value ??= { log: props.log, reply_count: props.reply_count };
}
/** Goes to the newest line and stays there. */
function follow(): void {
    kept.value = null;
    void nextTick(() => { if (pane.value !== null) pane.value.scrollTop = pane.value.scrollHeight; });
}
watch(shown, () => { if (kept.value === null) follow(); });
watch(() => props.is_connected, connected => { if (connected) refusal.value = ''; });
onMounted(follow);
onBeforeUnmount(() => { history.value.left = history.value.leave()?.text ?? line.value; });
</script>

<style scoped>
.console { display: grid; gap: 0.4rem; }
.console__row { display: flex; gap: 0.4rem; align-items: center; flex-wrap: wrap; font-size: 0.8rem; }
.console__send { display: flex; gap: 0.5rem; }
.console__send :deep(input) { flex: 1; min-width: 0; font-family: monospace; }
.console__refusal { margin: 0; color: #ffbc9b; }
.console__log { margin: 0; min-height: 6rem; max-height: 12rem; overflow: auto; background: #14161a; padding: 0.5rem; border-radius: 6px; font-size: 0.8rem; }
.console__newer { justify-self: start; background: transparent; color: inherit; border: 1px solid currentColor; font: inherit; padding: 0.2rem 0.6rem; cursor: pointer; }
</style>
