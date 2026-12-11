<template>
  <div class="console">
    <div class="console__row" role="group" aria-label="Realtime characters">
      <Button size="small" severity="secondary" label="Status ?" :disabled="!is_connected" data-testid="console-status" @click="ask_status" />
      <Button size="small" severity="secondary" label="Stop jog ^Y" :disabled="!is_connected || is_halted" data-testid="console-stop-jog" @click="emit('send', STOP_JOG)" />
      <label><input v-model="is_quiet" type="checkbox" data-testid="console-quiet" /> Hide "ok"</label>
    </div>
    <form class="console__send" @submit.prevent="submit">
      <InputText v-model="line" aria-label="G-code line" placeholder="G0 X10 Y10" data-testid="control-input" @keydown.up.prevent="line = history.walk(-1)" @keydown.down.prevent="line = history.walk(1)" />
      <Button type="submit" label="Send" :disabled="!is_connected" data-testid="control-send" />
    </form>
    <pre class="console__log" data-testid="control-console">{{ shown.join('\n') }}</pre>
  </div>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { computed, ref } from 'vue';

// Ours
import { ConsoleHistory, without_acknowledgements } from '../../workshop/console_history';
import { STATUS, STOP_JOG } from '../../workshop/control_commands';

/** The console of the control program. */
const props = defineProps<{ log: readonly string[]; is_connected: boolean; is_halted: boolean; status_text: string }>();
const emit = defineEmits<{ send: [line: string] }>();
const history = new ConsoleHistory();
const line = ref('');
const is_quiet = ref(false);
const asked = ref(false);
const shown = computed(() => {
    const lines = is_quiet.value ? without_acknowledgements(props.log) : [...props.log];
    return asked.value ? [...lines, props.status_text] : lines;
});

/** Status replies are read continuously and kept out of the log; this shows the latest one. */
function ask_status(): void { asked.value = true; emit('send', STATUS); }

/** Sends the typed line and remembers it. */
function submit(): void {
    const text = line.value.trim();
    if (text === '') return;
    asked.value = false;
    history.add(text);
    emit('send', text);
    line.value = '';
}
</script>

<style scoped>
.console { display: grid; gap: 0.4rem; }
.console__row { display: flex; gap: 0.4rem; align-items: center; flex-wrap: wrap; font-size: 0.8rem; }
.console__send { display: flex; gap: 0.5rem; }
.console__send :deep(input) { flex: 1; font-family: monospace; }
.console__log { margin: 0; min-height: 6rem; max-height: 12rem; overflow: auto; background: #14161a; padding: 0.5rem; border-radius: 6px; font-size: 0.8rem; }
</style>
