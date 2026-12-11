<template>
  <section class="processes" data-testid="process-health">
    <h3>Processes</h3>
    <p v-if="store.error" role="alert">{{ store.error }}</p>
    <div class="processes__scroll">
      <table>
        <thead>
          <tr><th>Process</th><th>State</th><th>pid</th><th>Restarts</th><th>Memory</th><th>CPU</th><th>Last exit</th><th /></tr>
        </thead>
        <tbody>
          <tr v-for="item in store.processes" :key="item.process_id" :data-testid="`process-${item.process_id}`">
            <td>
              <RouterLink v-if="item.kind === 'firmware' && item.subject" :to="`/boards/${item.subject}`">{{ process_label(item) }}</RouterLink>
              <span v-else>{{ process_label(item) }}</span>
            </td>
            <td>{{ item.state }}</td>
            <td>{{ item.pid ?? '-' }}</td>
            <td>{{ item.restarts }}</td>
            <td>{{ memory_text(item.rss_bytes) }}</td>
            <td>{{ item.pid === null ? '-' : `${item.cpu_percent.toFixed(0)} %` }}</td>
            <td>{{ item.last_exit ?? '-' }}</td>
            <td>
              <Button
                v-if="is_restartable(item)" size="small" text :data-testid="`restart-process-${item.process_id}`"
                :label="confirming === item.process_id ? 'Confirm restart' : 'Restart'" @click="restart(item.process_id)"
              />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <p v-if="confirming" role="status">The machine freezes while the simulator rebuilds the workpiece from its journal.</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { RouterLink } from 'vue-router';

// Ours
import { is_restartable, memory_text, process_label } from '../../format/process_row';
import { use_processes_store } from '../../stores/processes';

/** The bench's processes, with a restart button where a restart is possible. */
const store = use_processes_store();
const confirming = ref<string | null>(null);
let stop: (() => void) | null = null;

/** The first press asks, the second restarts. */
function restart(process_id: string): void {
    if (confirming.value !== process_id) {
        confirming.value = process_id;
        return;
    }
    confirming.value = null;
    void store.restart(process_id);
}

onMounted(() => { stop = store.follow(); });
onBeforeUnmount(() => stop?.());
</script>

<style scoped>
.processes__scroll { overflow-x: auto; }
table { border-collapse: collapse; width: 100%; }
th, td { text-align: left; padding: 0.3rem 0.75rem 0.3rem 0; border-bottom: 1px solid var(--p-content-border-color); }
</style>
