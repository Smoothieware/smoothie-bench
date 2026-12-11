<template>
  <section class="recorder" data-testid="session-recorder">
    <p v-if="!store.session" role="status">No live session is running, so there is nothing to record.</p>
    <template v-else-if="store.active">
      <p role="status">
        Recording <strong>{{ store.active.name }}</strong>: {{ store.active.records }} records, {{ size_text(store.active.bytes) }}.
        <span v-if="store.active.is_lossy">Some entries were dropped.</span>
        <span v-if="store.active.is_failed">Writing the file failed.</span>
      </p>
      <Button label="Stop recording" data-testid="stop-recording" :disabled="store.is_busy" @click="void store.set_recording('stop', '')" />
    </template>
    <form v-else @submit.prevent="void store.set_recording('start', name)">
      <label for="recording-name">Name (optional)</label>
      <InputText id="recording-name" v-model="name" data-testid="recording-name" maxlength="64" />
      <Button type="submit" label="Start recording" data-testid="start-recording" :disabled="store.is_busy" />
    </form>
  </section>
</template>

<script setup lang="ts">
// External
import Button from 'primevue/button';
import InputText from 'primevue/inputtext';
import { ref } from 'vue';

// Ours
import { size_text } from '../../format/recording_row';
import { use_recordings_store } from '../../stores/recordings';

/** Starts and stops the recording of the live session. */
const store = use_recordings_store();
const name = ref('');
</script>

<style scoped>
.recorder form { display: flex; align-items: center; gap: 0.75rem; flex-wrap: wrap; }
</style>
