<template>
  <section class="warnings" :aria-labelledby="title_id" data-testid="warnings">
    <h2 :id="title_id" tabindex="-1"><IconAlertTriangle :size="16" aria-hidden="true" /> Warning history</h2>
    <p v-if="store.error" role="alert">{{ store.error }}</p>
    <p v-if="store.history_error" role="alert">
      Could not restore warning history. {{ store.history_error }}
      <button type="button" @click="void store.recover()">Retry</button>
    </p>
    <div role="status">
      <p v-if="store.is_recovering">Restoring retained warnings…</p>
      <p v-else-if="store.is_disconnect_gap_possible">Warnings may have been missed while the simulator was unreachable.</p>
      <p v-if="store.missed > 0">Warning stream skipped {{ store.missed }} {{ store.missed === 1 ? 'message' : 'messages' }}.</p>
      <p v-if="store.journal_dropped > 0">{{ store.journal_dropped }} older warnings are no longer in the simulator’s history.</p>
      <p v-if="store.discarded > 0">{{ store.discarded }} older warnings were removed from this view.</p>
    </div>
    <div v-if="store.history.length > 0" class="warnings__filters">
      <label>Filter warnings <input v-model="query" type="search" @input="page = 0"></label>
      <label>
        Severity
        <select v-model="severity" @change="page = 0">
          <option value="all">All</option>
          <option value="problem">Problems</option>
          <option value="caution">Cautions</option>
          <option value="info">Information</option>
        </select>
      </label>
    </div>
    <p v-if="problem !== null" class="warnings__item warnings__item--problem" data-testid="client-problem">
      <IconPlugConnectedX :size="14" aria-hidden="true" /> <code>{{ problem.code }}</code> {{ problem.message }}
    </p>
    <table v-if="visible.length > 0" :aria-labelledby="title_id">
      <thead><tr><th scope="col">Warning</th><th scope="col">Simulated time</th></tr></thead>
      <tbody>
        <tr
          v-for="warning in visible" :key="warning.warning_id"
          :class="['warnings__item', `warnings__item--${warning.severity}`]"
        >
          <td>
            <IconInfoCircle v-if="warning.severity === 'info'" :size="14" aria-hidden="true" />
            <IconAlertTriangle v-else :size="14" aria-hidden="true" />
            <span class="warnings__severity">{{ severity_names[warning.severity] }}</span>
            <code>{{ warning.code }}</code>
            <p>{{ warning.message }}</p>
            <p v-if="warning.is_unsupported_notice" class="warnings__subject">Unsupported by this bench</p>
            <p v-if="warning.subject" class="warnings__subject">{{ warning.subject }}</p>
            <p v-if="context_label(warning)" class="warnings__subject">{{ context_label(warning) }}</p>
            <div class="warnings__actions">
              <button
                v-if="can_highlight && warning.context.position_mm !== null" type="button" @click="emit('highlight', warning)"
              >Show in 3D</button>
              <button
                type="button" :aria-disabled="store.acknowledged.has(warning.warning_id) || store.pending.has(warning.warning_id)"
                @click="void store.acknowledge(warning.warning_id)"
              >{{ store.acknowledged.has(warning.warning_id) ? 'Acknowledged' : 'Acknowledge' }}</button>
            </div>
          </td>
          <td>
            <button v-if="can_seek" type="button" :aria-label="`Seek to ${format_sim_time(warning.sim_time_us)}`" @click="emit('seek', warning.sim_time_us)">
              {{ format_sim_time(warning.sim_time_us) }}
            </button>
            <span v-else class="warnings__subject">{{ format_sim_time(warning.sim_time_us) }}</span>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-else-if="problem === null" class="warnings__subject">
      {{ store.history.length === 0 ? 'No warnings' : 'No warnings match the filter' }}
    </p>
    <div v-if="last_page > 0" class="warnings__pages">
      <button type="button" :disabled="current_page === 0" @click="page = current_page - 1">Previous</button>
      <span>{{ current_page + 1 }} / {{ last_page + 1 }}</span>
      <button type="button" :disabled="current_page === last_page" @click="page = current_page + 1">Next</button>
    </div>
  </section>
</template>

<script setup lang="ts">
// External
import { IconAlertTriangle, IconInfoCircle, IconPlugConnectedX } from '@tabler/icons-vue';
import { computed, ref, useId } from 'vue';

// Ours
import type { SessionWarning, WarningSeverity } from '@shared-types/generated';
import { format_sim_time } from '../format/format';
import type { ClientProblem } from '../stores/session';
import { use_warnings_store } from '../stores/warnings';

const props = defineProps<{ problem: ClientProblem | null; can_seek?: boolean; can_highlight?: boolean; heading_id?: string }>();
const emit = defineEmits<{ seek: [sim_time_us: number]; highlight: [warning: SessionWarning] }>();
const fallback_id = useId();
const title_id = computed(() => props.heading_id ?? fallback_id);
const PAGE_SIZE = 50;
const store = use_warnings_store();
const query = ref('');
const severity = ref<WarningSeverity | 'all'>('all');
const severity_names: Record<WarningSeverity, string> = { info: 'Information', caution: 'Caution', problem: 'Problem' };
const page = ref(0);
/** Describes the identifiers received from the simulator without parsing a display subject. */
function context_label(warning: SessionWarning): string {
    const { board_id, axis_id, tool_id } = warning.context;
    return [board_id === null ? '' : `Board ${board_id}`, axis_id === null ? '' : `Axis ${axis_id}`,
        tool_id === null ? '' : `Tool ${tool_id}`].filter(Boolean).join(' · ');
}
const filtered = computed(() => {
    const text = query.value.toLowerCase().trim();
    return store.history.filter(warning => (severity.value === 'all' || warning.severity === severity.value)
        && (text === '' || `${warning.code} ${warning.subject ?? ''} ${warning.message} ${context_label(warning)}`.toLowerCase().includes(text)));
});
const last_page = computed(() => Math.max(0, Math.ceil(filtered.value.length / PAGE_SIZE) - 1));
const current_page = computed(() => Math.min(page.value, last_page.value));
const visible = computed(() => filtered.value.slice(current_page.value * PAGE_SIZE, (current_page.value + 1) * PAGE_SIZE));
</script>

<style scoped>
.warnings h2 { display: flex; align-items: center; gap: 0.35rem; margin: 0 0 0.5rem; font-size: 0.95rem; }
.warnings__filters, .warnings__pages { display: flex; flex-wrap: wrap; gap: 0.4rem 0.65rem; align-items: center; margin: 0.45rem 0; }
.warnings__filters label { display: inline-flex; gap: 0.3rem; align-items: center; }
.warnings input, .warnings select, .warnings button { color: inherit; background: #252b34; border: 1px solid #536274; border-radius: 0.25rem; padding: 0.2rem 0.4rem; }
.warnings input { width: 7rem; }
.warnings button:enabled:not([aria-disabled="true"]) { cursor: pointer; }
.warnings button:disabled, .warnings button[aria-disabled="true"] { opacity: 0.65; }
.warnings :focus-visible { outline: 2px solid #9cc7ff; outline-offset: 2px; }
.warnings p { margin: 0.3rem 0; }
.warnings table { width: 100%; border-collapse: separate; border-spacing: 0 0.3rem; font-size: 0.8rem; }
.warnings th { text-align: left; }
.warnings th, .warnings td, .warnings p.warnings__item { padding: 0.25rem 0.4rem; vertical-align: top; }
.warnings td { overflow-wrap: anywhere; }
.warnings td:last-child { white-space: nowrap; }
.warnings__item { background: #1b1e22; }
.warnings__item > td:first-child, .warnings p.warnings__item { border-left: 3px solid #4a525c; }
.warnings__item--caution > td:first-child { border-color: #f2c94c; }
.warnings__item--problem > td:first-child, .warnings p.warnings__item--problem { border-color: #ff6b5a; }
.warnings__item code { color: #9cc7ff; }
.warnings__severity { margin: 0 0.3rem; }
.warnings__subject { color: #9aa3ad; }
.warnings__actions { display: flex; flex-wrap: wrap; gap: 0.3rem; }
</style>
