<template>
  <section v-if="details" class="details" data-testid="recording-details">
    <h3>{{ details.summary.name }}</h3>
    <p>Recorded by version {{ details.bench_version }}. {{ details.note }}</p>
    <h4>Markers</h4>
    <p v-if="details.markers.length === 0">None.</p>
    <ul v-else>
      <li v-for="(marker, index) in details.markers" :key="index">
        {{ duration_text(marker.wall_offset_us) }} {{ marker.label }}
        <Button
          v-if="marker.sim_time_us !== null" size="small" text label="Replay from here" :data-testid="`replay-marker-${index}`"
          :disabled="is_starting || (!details.definition && !machine_id)" @click="void replay(marker.sim_time_us)"
        />
      </li>
    </ul>
    <template v-for="(file, index) in files" :key="index">
      <details>
        <summary>{{ file.title }}</summary>
        <pre>{{ file.text }}</pre>
      </details>
    </template>
    <details v-if="details.definition">
      <summary>Machine definition at the start</summary>
      <pre>{{ JSON.stringify(details.definition, null, 2) }}</pre>
    </details>
    <label v-if="!details.definition">
      This recording holds no machine definition. Replay on
      <select v-model="machine_id" data-testid="replay-machine">
        <option value="">choose a machine</option>
        <option v-for="machine in machines" :key="machine.id" :value="machine.id">{{ machine.name }}</option>
      </select>
    </label>
    <Button :disabled="!details.definition && !machine_id" label="Replay" :loading="is_starting" data-testid="replay-recording" @click="void replay(null)" />
    <p v-if="problem" role="alert">The replay could not start: {{ problem }}</p>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import { computed, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import type { MachineSummary } from '@shared-types/generated';

// Ours
import { card_files } from '../../format/recording_files';
import { duration_text } from '../../format/recording_row';
import { use_services } from '../../services';
import { use_recordings_store } from '../../stores/recordings';

/** What one recording holds. */
const store = use_recordings_store();
const details = computed(() => store.details);
const files = computed(() => card_files(details.value?.generations ?? []));
const services = use_services();
const router = useRouter();
const is_starting = ref(false);
const problem = ref('');
const machines = ref<readonly MachineSummary[]>([]);
const machine_id = ref('');
watch(() => details.value?.summary.id, async () => {
    problem.value = '';
    machine_id.value = '';
    if (!details.value || details.value.definition) return;
    const listed = await services.definitions.list();
    if (listed.is_ok) machines.value = listed.value.items;
}, { immediate: true });

/** A new replay takes a moment to accept commands, so the seek is tried for a few seconds. */
async function seek_to(session_id: string, sim_time_us: number): Promise<void> {
    for (let attempt = 0; attempt < 20; attempt += 1) {
        const result = await services.api.set_playback(session_id, { is_paused: null, speed: null, seek_sim_time_us: sim_time_us });
        if (result.is_ok) return;
        problem.value = result.error.message;
        await new Promise(resolve => setTimeout(resolve, 250));
    }
}

/** Starts a replay session, from a marker when given, and opens it on the simulation page. */
async function replay(from_us: number | null): Promise<void> {
    const id = details.value?.summary.id;
    if (!id) return;
    is_starting.value = true;
    problem.value = '';
    const result = await services.recordings.replay(id, details.value?.definition ? undefined : machine_id.value);
    if (result.is_ok && from_us !== null) await seek_to(result.value.id, from_us);
    is_starting.value = false;
    if (result.is_ok) await router.push({ name: 'simulation', params: { session_id: result.value.id } });
    else problem.value = result.error.message;
}
</script>

<style scoped>
pre { overflow: auto; max-height: 24rem; background: var(--p-content-hover-background); padding: 0.75rem; }
</style>
