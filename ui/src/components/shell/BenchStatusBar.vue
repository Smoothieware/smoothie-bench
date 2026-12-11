<template>
  <footer class="bench-status" aria-label="Bench status">
    <template v-if="snapshot">
      <span>Simulated {{ format_sim_time(snapshot.sim_time_us) }}</span>
      <span>{{ Math.round(snapshot.flow.records_in_per_s).toLocaleString() }} records/s</span>
      <span :class="{ 'bench-status__warning': snapshot.flow.dropped_records > 0 }">Dropped {{ snapshot.flow.dropped_records.toLocaleString() }}</span>
      <details class="bench-status__warnings" @toggle="on_warnings_toggle">
        <summary>{{ warning_status }}</summary>
        <WarningsList v-if="show_warnings" :problem="session.last_problem" :can_seek="session.summary?.can_seek" @seek="time => void session.seek(time)" />
      </details>
    </template>
    <span v-if="jobs.running_count > 0">{{ jobs.running_count }} {{ jobs.running_count === 1 ? 'background job' : 'background jobs' }} running</span>
    <RouterLink class="bench-status__processes" :class="{ 'bench-status__warning': processes.has_process_problem }" to="/boards">
      <IconPointFilled :size="14" :class="{ 'bench-status__running': processes.is_all_running }" />
      {{ processes.is_all_running ? 'All processes running' : process_status }}
    </RouterLink>
    <span v-if="system.version">Bench {{ system.version.server_version }} · API {{ system.version.api_version }}</span>
  </footer>
</template>

<script setup lang="ts">
// External
import { IconPointFilled } from '@tabler/icons-vue';
import { computed, ref } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import WarningsList from '../WarningsList.vue';
import { format_sim_time } from '../../format/format';
import { use_jobs_store } from '../../stores/jobs';
import { use_machine_store } from '../../stores/machine';
import { use_processes_store } from '../../stores/processes';
import { use_session_store } from '../../stores/session';
import { use_system_store } from '../../stores/system';
import { use_warnings_store } from '../../stores/warnings';

const machine = use_machine_store();
const jobs = use_jobs_store();
const processes = use_processes_store();
const session = use_session_store();
const system = use_system_store();
const warnings = use_warnings_store();
const show_warnings = ref(false);
/** Mounts the global warning table only while its disclosure is open. */
function on_warnings_toggle(event: Event): void {
    if (event.currentTarget instanceof HTMLDetailsElement) show_warnings.value = event.currentTarget.open;
}
const snapshot = computed(() => machine.snapshot);
const warning_status = computed(() => {
    const counts = warnings.unacknowledged;
    return [
        ['problem', counts.problem + Number(session.last_problem !== null)],
        ['caution', counts.caution],
        ['info', counts.info],
    ].flatMap(([label, count]) => count === 0 ? [] : [`${count} ${label}${label !== 'info' && count !== 1 ? 's' : ''}`])
        .join(' · ') || 'No unacknowledged warnings';
});
const process_status = computed(() => processes.has_process_problem
    ? 'Processes need attention'
    : system.health === null ? 'Process status unavailable' : `Bench health: ${system.health.status}`);
</script>

<style scoped>
.bench-status { display: flex; flex-wrap: wrap; align-items: center; gap: 0.3rem 0.9rem; padding: 0.25rem 1rem; border-top: 1px solid #262a30; background: #1b1e22; color: #b7c1cc; font-size: 0.75rem; }
.bench-status__processes { display: inline-flex; gap: 0.2rem; align-items: center; color: inherit; margin-inline-start: auto; }
.bench-status__running { color: #85d6a1; }
.bench-status__warning { color: #ffe0ad; }
.bench-status__warnings { position: relative; }
.bench-status__warnings summary { cursor: pointer; }
.bench-status__warnings :deep(.warnings) { position: absolute; bottom: calc(100% + 0.4rem); inset-inline-end: 0; z-index: 4; width: min(22rem, 95vw); max-height: 18rem; overflow: auto; background: #1b1e22; border: 1px solid #3b4149; border-radius: 0.35rem; box-shadow: 0 0.5rem 1.5rem #0008; }
</style>
