<template>
  <details @toggle="on_toggle">
    <summary>Board inputs</summary>
    <p v-if="problem" role="alert">{{ problem }}</p>
    <p v-else-if="items.length === 0 && !busy">No driven inputs reported.</p>
    <p v-if="history_notice" role="status">{{ history_notice }}</p>
    <ul v-if="items.length">
      <li v-for="input in items" :key="JSON.stringify([input.board_id, input.pin, input.role])">
        <div>{{ input.role }} · {{ input.board_id }} {{ input.pin }}</div>
        <div v-if="input.source === 'firmware'">Firmware idle level</div>
        <div v-else>Written · {{ input.source === 'user' ? 'Forced' : 'Model' }} · {{ input.level ? 'High' : 'Low' }}</div>
        <div>{{ pin_diagnostics(input) }}</div>
        <button v-if="input.level !== 1" type="button" :disabled="busy" @click="void change(input, 1)">
          Force high
        </button>
        <button v-if="input.level !== 0" type="button" :disabled="busy" @click="void change(input, 0)">
          Force low
        </button>
        <button v-if="input.source !== 'model'" type="button" :disabled="busy" @click="void change(input, null)">
          Return to model
        </button>
        <button v-if="input.source !== 'firmware'" type="button" :disabled="busy" @click="void change(input, 'firmware')">
          Use firmware idle level
        </button>
      </li>
    </ul>
    <button type="button" :disabled="busy" @click="void refresh()">Refresh inputs</button>
  </details>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue';
import type { DrivenInput, InputView } from '@shared-types/generated';
import { use_services } from '../services';

const props = defineProps<{ session_id: string; diagnostics: InputView[] }>();
const { api, ws } = use_services();
const items = ref<DrivenInput[]>([]);
const busy = ref(false);
const problem = ref('');
const history_notice = ref('');
const lifetime = new AbortController();
let unsubscribe: (() => void) | undefined;
let updates_received = 0;
onBeforeUnmount(() => {
    unsubscribe?.();
    lifetime.abort();
});

function pin_diagnostics(input: DrivenInput): string {
    const index = (input.pin.charCodeAt(1) - 'A'.charCodeAt(0)) * 16 + Number(input.pin.slice(2));
    const rows = props.diagnostics.filter(row => row.board_id === input.board_id && row.pin === index);
    if (rows.length === 0) return 'Waiting for board diagnostics';
    const model = rows.some(row => row.active) ? 'Active' : 'Inactive';
    if (input.source === 'firmware') return `Model · ${model}`;
    const read = rows[0]?.firmware_read;
    const firmware = read == null ? 'Pending' : read ? 'High' : 'Low';
    return `Model · ${model} · Firmware read · ${firmware}`;
}

async function load_inputs(): Promise<void> {
    const previous_updates = updates_received;
    const result = await api.get_inputs(props.session_id, lifetime.signal);
    if (result.is_ok) {
        if (updates_received === previous_updates) items.value = result.value.items;
    } else if (!lifetime.signal.aborted) {
        problem.value = result.error.message;
    }
}

async function refresh(): Promise<void> {
    if (busy.value) return;
    busy.value = true;
    problem.value = '';
    try {
        await load_inputs();
    } finally {
        busy.value = false;
    }
}

/** Switch the pin's electrical owner or force a level. */
async function change(input: DrivenInput, level: 0 | 1 | null | 'firmware'): Promise<void> {
    if (busy.value) return;
    busy.value = true;
    problem.value = '';
    try {
        const result = level === 'firmware'
            ? await api.set_input_firmware_idle(props.session_id, input.board_id, input.pin, lifetime.signal)
            : await api.set_input(
                props.session_id, input.board_id, input.pin, level === null ? null : { level }, lifetime.signal,
            );
        if (result.is_ok) {
            await load_inputs();
        } else if (!lifetime.signal.aborted) {
            problem.value = result.error.message;
        }
    } finally {
        busy.value = false;
    }
}

function on_toggle(event: Event): void {
    if (!(event.currentTarget instanceof HTMLDetailsElement)) return;
    if (!event.currentTarget.open) {
        unsubscribe?.();
        unsubscribe = undefined;
        return;
    }
    history_notice.value = '';
    unsubscribe = ws.subscribe({ kind: 'inputs', session_id: props.session_id }, {
        on_inputs: inputs => {
            updates_received += 1;
            items.value = inputs;
        },
        on_input_gap: dropped => {
            updates_received += 1;
            history_notice.value = dropped === null
                ? 'Input history restarted.'
                : `Missed ${dropped} input ${dropped === 1 ? 'transition' : 'transitions'}.`;
        },
        on_error: (_code, message) => { problem.value = message; },
    });
    void refresh();
}
</script>

<style scoped>
ul {
    display: grid;
    gap: 0.65rem;
    list-style: none;
    padding: 0;
}

li button + button {
    margin-inline-start: 0.5rem;
}
</style>
