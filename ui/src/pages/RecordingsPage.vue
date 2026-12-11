<template>
  <main class="recordings" data-testid="recordings-page">
    <header>
      <h2>Recordings</h2>
      <label class="recordings__upload">
        Upload a .sbrec file
        <input type="file" accept=".sbrec,.zst" data-testid="upload-recording" :disabled="store.is_busy" @change="upload">
      </label>
    </header>
    <ErrorBoundary label="Session recording"><SessionRecorder /></ErrorBoundary>
    <p v-if="store.error" role="alert">{{ store.error }}</p>
    <ErrorBoundary label="Recording list"><RecordingsTable v-if="store.is_loaded" /></ErrorBoundary>
    <ErrorBoundary label="Recording details"><RecordingDetails /></ErrorBoundary>
  </main>
</template>

<script setup lang="ts">
// External
import { onBeforeUnmount, onMounted } from 'vue';

// Ours
import ErrorBoundary from '../components/ErrorBoundary.vue';
import RecordingDetails from '../components/recordings/RecordingDetails.vue';
import RecordingsTable from '../components/recordings/RecordingsTable.vue';
import SessionRecorder from '../components/recordings/SessionRecorder.vue';
import { use_recordings_store } from '../stores/recordings';

/** Recording the live session and managing recorded files. */
const store = use_recordings_store();
let unfollow: (() => void) | null = null;

/** Uploads the chosen file; the field is cleared so the same file can be chosen again. */
function upload(event: Event): void {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file !== undefined) void store.upload(file);
}

onMounted(() => { unfollow = store.follow(); });
onBeforeUnmount(() => unfollow?.());
</script>

<style scoped>
.recordings { padding: 1rem; }
.recordings header { display: flex; align-items: center; justify-content: space-between; gap: 1rem; flex-wrap: wrap; }
.recordings__upload { display: flex; align-items: center; gap: 0.5rem; }
</style>
