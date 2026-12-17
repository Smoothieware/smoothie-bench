<template>
  <section class="monitor" data-testid="machine-monitor" aria-label="Machine monitor">
    <header class="monitor__bar">
      <div role="group" aria-label="Which machines">
        <button type="button" :aria-pressed="!is_attention" data-testid="monitor-all" @click="is_attention = false">All ({{ rows.length }})</button>
        <button type="button" :aria-pressed="is_attention" data-testid="monitor-attention" @click="is_attention = true">Needs attention ({{ attention_count }})</button>
      </div>
      <span :class="{ monitor__stale: directory.is_stale }" data-testid="monitor-directory">{{ directory.is_stale ? 'Board list unavailable, last read' : 'Board list read' }} {{ age_text(directory.at_ms, now_ms) }}</span>
    </header>
    <div v-if="rows.length === 0" class="monitor__empty">
      <p>No machine stands in this workshop.</p>
      <button type="button" data-testid="monitor-shop" @click="emit('open_app', 'browser')">Open the shop</button>
    </div>
    <p v-else-if="shown.length === 0" class="monitor__empty" data-testid="monitor-calm">No machine needs attention.</p>
    <ul v-else>
      <li v-for="row in shown" :key="row.item_id" :data-testid="`monitor-${row.item_id}`" :data-phase="row.phase" @focusin="focused_id = row.item_id" @focusout="on_focus_out">
        <button type="button" class="monitor__row" :aria-expanded="opened === row.item_id" @click="opened = opened === row.item_id ? null : row.item_id">
          <span class="monitor__lamp" aria-hidden="true" />
          <span class="monitor__name">{{ row.name }}<small>{{ row.bench }}</small></span>
          <span class="monitor__state">{{ is_attention && !needs_attention(row) ? `Resolved · ${row.label}` : row.label }}<small v-if="row.detail !== null && needs_attention(row)">{{ row.detail }}</small></span>
          <span class="monitor__facts">
            <span v-if="row.tool !== null">{{ row.tool }}</span>
            <span v-if="row.quantity !== null">{{ row.quantity }}</span>
            <span v-if="row.job_percent !== null">Job {{ Math.round(row.job_percent) }} %</span>
          </span>
          <span class="monitor__age">{{ row.phase === 'off' ? '' : row.updated_at_ms === null ? 'No data yet' : `Updated ${age_text(row.updated_at_ms, now_ms)}` }}</span>
        </button>
        <div v-if="opened === row.item_id" class="monitor__detail">
          <p v-if="row.detail !== null">{{ row.detail }}</p>
          <dl>
            <dt>Board</dt><dd>{{ row.board_id === null ? 'none' : `${row.board_id} · ${row.board_state ?? 'not listed'}` }}</dd>
            <dt>Session</dt><dd>{{ row.session_id ?? 'none' }}</dd>
          </dl>
          <button type="button" :disabled="is_linking || row.board_id === null" :data-testid="`monitor-control-${row.item_id}`" @click="control(row.item_id)">Open control</button>
          <button type="button" :data-testid="`monitor-visit-${row.item_id}`" @click="emit('visit', row.item_id)">Go to machine</button>
        </div>
      </li>
    </ul>
    <p v-if="problem !== ''" role="alert">{{ problem }}</p>
  </section>
</template>

<script setup lang="ts">
// External
import { computed, onBeforeUnmount, ref } from 'vue';

// Ours
import { use_workshop_store } from '../../stores/workshop';
import { link_device } from '../../workshop/device_link';
import { age_text } from '../../workshop/link_diagnosis';
import { current_row, monitor_order, needs_attention, use_machine_monitor } from '../../workshop/machine_monitor';

/** Every machine of the workshop at a glance. It shows what the room already knows and asks the server nothing. */
const props = defineProps<{ device?: string }>();
const emit = defineEmits<{ open_app: [id: string]; visit: [item_id: string] }>();
const feed = use_machine_monitor();
const store = use_workshop_store();
const is_attention = ref(false);
const opened = ref<string | null>(null);
/** The row with the keys stays in the filtered list even when it recovers. */
const focused_id = ref<string | null>(null);
const is_linking = ref(false);
const problem = ref('');
const now_ms = ref(Date.now());
const clock = setInterval(() => { now_ms.value = Date.now(); }, 1000);
onBeforeUnmount(() => clearInterval(clock));

const rows = computed(() => [...feed?.rows.values() ?? []].sort(monitor_order).map(row => current_row(row, now_ms.value)));
const attention_count = computed(() => rows.value.filter(needs_attention).length);
const shown = computed(() => is_attention.value ? rows.value.filter(row => needs_attention(row) || row.item_id === focused_id.value) : rows.value);
const directory = computed(() => feed?.directory.value ?? { at_ms: null, is_stale: true });

/** The keys left a row. */
function on_focus_out(event: FocusEvent): void {
    const row = event.currentTarget as HTMLElement;
    if (!(event.relatedTarget instanceof Node && row.contains(event.relatedTarget))) focused_id.value = null;
}
/** Pins this laptop to the machine and shows its controls. Nothing is sent to the machine. */
async function control(item_id: string): Promise<void> {
    if (props.device === undefined || is_linking.value) return;
    is_linking.value = true;
    problem.value = await link_device(store, props.device, item_id);
    is_linking.value = false;
    if (problem.value === '') emit('open_app', 'control');
}
</script>

<style scoped>
.monitor { container-type: inline-size; display: grid; gap: 0.6rem; align-content: start; }
.monitor__bar, .monitor__bar > div { display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; }
.monitor__bar > span { margin-left: auto; opacity: 0.8; font-size: 0.85rem; }
.monitor__stale { color: var(--px-amber); }
.monitor button { font: inherit; color: inherit; cursor: pointer; background: var(--px-face-raised); border: 1px solid var(--px-ink); padding: 0.35rem 0.6rem; }
.monitor button[aria-pressed=true] { background: var(--px-teal-dark); }
.monitor button:disabled { opacity: 0.5; cursor: default; }
.monitor ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.3rem; }
.monitor .monitor__row { width: 100%; display: grid; grid-template-columns: 0.8rem minmax(8rem, 2fr) minmax(7rem, 1.5fr) minmax(0, 2fr) minmax(7rem, auto); gap: 0.6rem; align-items: center; text-align: left; }
.monitor__name { font-weight: 600; overflow-wrap: anywhere; }
.monitor__name small, .monitor__state small { display: block; font-weight: 400; opacity: 0.75; }
.monitor__facts { display: flex; flex-wrap: wrap; gap: 0 0.8rem; }
.monitor__age { text-align: right; font-size: 0.85rem; opacity: 0.8; font-variant-numeric: tabular-nums; }
.monitor__lamp { width: 0.8rem; height: 0.8rem; background: #59608a; }
[data-phase=running] .monitor__lamp, [data-phase=ready] .monitor__lamp { background: #7fd17a; }
[data-phase=paused] .monitor__lamp, [data-phase=waiting] .monitor__lamp, [data-phase=starting] .monitor__lamp { background: #64b5f6; }
[data-phase=caution] .monitor__lamp, [data-phase=no_data] .monitor__lamp { background: var(--px-amber); }
[data-phase=fault] .monitor__lamp { background: var(--px-red); }
[data-phase=fault] .monitor__state, [data-phase=caution] .monitor__state, [data-phase=no_data] .monitor__state { font-weight: 600; }
.monitor__detail { display: flex; flex-wrap: wrap; gap: 0.4rem 0.8rem; align-items: center; padding: 0.5rem 0.6rem; background: var(--px-well); }
.monitor__detail p { margin: 0; flex-basis: 100%; }
.monitor__detail dl { margin: 0 auto 0 0; display: grid; grid-template-columns: auto 1fr; gap: 0 0.6rem; overflow-wrap: anywhere; }
.monitor__detail dd { margin: 0; }
.monitor__empty { padding: 1.5rem; text-align: center; }
@container (max-width: 34rem) {
  .monitor .monitor__row { grid-template-columns: 0.8rem 1fr auto; }
  .monitor__facts, .monitor__age { grid-column: 2 / -1; text-align: left; }
}
</style>
