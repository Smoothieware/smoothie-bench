<template>
  <details>
    <summary>Probe results</summary>
    <label v-if="is_live">
      Probe pacing
      <select :value="pacing_mode ?? ''" :disabled="pacing_mode === null || pacing_busy" @change="void set_pacing($event)">
        <option value="" disabled>Loading</option>
        <option value="lockstep">Lockstep</option>
        <option value="lookahead">Lookahead</option>
      </select>
    </label>
    <p v-if="pacing_problem" role="alert">{{ pacing_problem }}</p>
    <p v-if="problem" role="alert">{{ problem }}</p>
    <p v-else-if="!rows.length && !busy">No probe results.</p>
    <template v-if="rows.length">
      <div class="probe-panel__table">
        <table>
          <thead>
            <tr>
              <th scope="col">Edge time</th><th scope="col">Sensor</th><th scope="col">Transition</th><th scope="col">Part position</th>
              <th scope="col">Source</th><th scope="col">Deviation</th><th scope="col">Body</th><th scope="col">Surface normal</th><th scope="col">Display normal</th><th scope="col">Material</th><th scope="col">Tool length</th>
              <th scope="col">Contact tolerance</th><th scope="col">Effective resolution</th>
              <th scope="col">Pacing</th><th scope="col">Firmware time</th><th scope="col">Max. lateness</th><th scope="col">Travel budget</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in rows" :key="row.index">
              <td>{{ format_sim_time(row.sim_time_us) }}</td>
              <td>{{ row.probe_id }}</td>
              <td>{{ row.is_contact ? 'Contact' : 'Release' }}</td>
              <td>{{ format_point(row.position_mm) }} mm{{ row.source === 'endstop' ? ' (machine frame)' : '' }}</td>
              <td>{{ row.source.replace('_', ' ') }}</td>
              <td>{{ row.deviation_mm != null ? `${(row.deviation_mm * 1000).toFixed(2)} µm` : '—' }}</td>
              <td>{{ row.body_id ?? '—' }}</td>
              <td>{{ row.normal ? format_point(row.normal) : '—' }}</td>
              <td>{{ row.display_normal ? format_point(row.display_normal) : '—' }}</td>
              <td>{{ row.material ?? '—' }}</td>
              <td>{{ row.tool_length ? `${row.tool_length.length_mm.toFixed(3)} mm (${row.tool_length.tool_id})` : '—' }}</td>
              <td>{{ row.contact_tolerance_um != null ? `${row.contact_tolerance_um.toFixed(2)} µm` : '—' }}</td>
              <td>{{ row.effective_resolution_um != null ? `${row.effective_resolution_um.toFixed(2)} µm` : '—' }}</td>
              <td>{{ row.timing?.pacing_mode ?? '—' }}</td>
              <td>{{ row.timing ? format_applied(row.timing) : '—' }}</td>
              <td>{{ row.timing ? `${row.timing.lateness_us} µs` : '—' }}</td>
              <td>{{ row.timing?.error_budget_mm != null ? `${(row.timing.error_budget_mm * 1000).toFixed(2)} µm` : '—' }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-if="summary?.grid">
        Plane over {{ summary.grid.count }} contacts: Z {{ summary.grid.min_z_mm.toFixed(3) }} to
        {{ summary.grid.max_z_mm.toFixed(3) }} mm, flatness {{ (summary.grid.flatness_mm * 1000).toFixed(1) }} µm,
        slope X {{ (summary.grid.slope_x * 1000).toFixed(3) }} and Y {{ (summary.grid.slope_y * 1000).toFixed(3) }} µm/mm.
      </p>
      <p v-if="summary?.edge">
        Opposing faces: centre {{ format_point(summary.edge.centre_mm) }} mm, trigger separation
        {{ summary.edge.separation_mm.toFixed(3) }} mm (includes the tip size).
      </p>
      <a :href="api.probe_csv_url(session_id)" download>Download CSV</a>
      <button type="button" :disabled="busy" @click="void clear()">Clear results</button>
    </template>
  </details>
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { ProbePacing, ProbeResult, ProbeSummary, ProbeTiming } from '@shared-types/generated';
import { format_sim_time, format_point } from '../format/format';
import { use_services } from '../services';

const props = defineProps<{ session_id: string; is_live: boolean }>();
const emit = defineEmits<{ results: [rows: ProbeResult[]] }>();
const { api, ws } = use_services();
const rows = ref<ProbeResult[]>([]);
const summary = ref<ProbeSummary | null>(null);
const problem = ref('');
const busy = ref(false);
const pacing_mode = ref<ProbePacing | null>(null);
const pacing_busy = ref(false);
const pacing_problem = ref('');
const lifetime = new AbortController();
let last_seq = 0;
let unsubscribe: (() => void) | undefined;
let stop_watching_connection: (() => void) | undefined;
let latest_update = 0;
let pacing_revision = 0;
watch(rows, value => emit('results', value), { immediate: true });
watch(() => rows.value.at(-1)?.index, async index => {
    if (index === undefined) {
        summary.value = null;
        return;
    }
    const result = await api.get_probe_summary(props.session_id, lifetime.signal);
    // A newer contact supersedes this answer.
    if (result.is_ok && rows.value.at(-1)?.index === index) summary.value = result.value;
});

function close(): void {
    unsubscribe?.();
    stop_watching_connection?.();
    unsubscribe = undefined;
    stop_watching_connection = undefined;
}

onBeforeUnmount(() => {
    close();
    lifetime.abort();
});

async function refresh(): Promise<void> {
    const update = latest_update;
    const revision = pacing_revision;
    const result = await api.get_probe_results(props.session_id, lifetime.signal);
    if (!result.is_ok) {
        if (!lifetime.signal.aborted) problem.value = result.error.message;
        return;
    }
    problem.value = '';
    if (revision === pacing_revision && !pacing_busy.value) pacing_mode.value = result.value.pacing_mode;
    if (update === latest_update) {
        rows.value = result.value.items;
    } else {
        const current = new Map(rows.value.map(row => [row.index, row]));
        for (const row of result.value.items) if (!current.has(row.index)) current.set(row.index, row);
        rows.value = [...current.values()].sort((a, b) => a.index - b.index).slice(-4096);
    }
}

function format_applied(timing: ProbeTiming): string {
    const { applied_from_us: from, applied_until_us: until } = timing;
    return from === until ? `${until} µs` : `${from}–${until} µs`;
}

async function set_pacing(event: Event): Promise<void> {
    const select = event.target;
    if (!(select instanceof HTMLSelectElement) || (select.value !== 'lockstep' && select.value !== 'lookahead')) return;
    pacing_busy.value = true;
    pacing_problem.value = '';
    pacing_revision += 1;
    try {
        const result = await api.set_probe_pacing(props.session_id, select.value, lifetime.signal);
        if (result.is_ok) pacing_mode.value = result.value;
        else if (!lifetime.signal.aborted) pacing_problem.value = result.error.message;
    } finally {
        select.value = pacing_mode.value ?? '';
        pacing_busy.value = false;
    }
}

async function clear(): Promise<void> {
    busy.value = true;
    try {
        const result = await api.clear_probe_results(props.session_id, lifetime.signal);
        if (!result.is_ok) {
            if (!lifetime.signal.aborted) problem.value = result.error.message;
            return;
        }
        rows.value = [];
        await refresh();
    } finally {
        busy.value = false;
    }
}

onMounted(() => {
    unsubscribe = ws.subscribe({ kind: 'probe_results', session_id: props.session_id }, {
        on_probe_result: event => {
            latest_update += 1;
            if (event.seq !== last_seq + 1 || rows.value.some(row => row.index === event.result.index)) {
                void refresh();
            } else {
                rows.value = [...rows.value, event.result].slice(-4096);
            }
            last_seq = event.seq;
        },
        on_error: (_code, message) => { problem.value = message; },
    });
    stop_watching_connection = ws.on_state(state => {
        if (state !== 'open') return;
        last_seq = 0;
        void refresh();
    });
    void refresh();
});
</script>

<style scoped>
.probe-panel__table {
    max-height: 16rem;
    overflow: auto;
}

td,
th {
    padding: 0.25rem 0.5rem;
    text-align: start;
}

a {
    margin-inline-end: 0.75rem;
}
</style>
