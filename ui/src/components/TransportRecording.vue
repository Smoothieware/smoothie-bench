<template>
  <div class="transport-recording">
    <button
      type="button" :disabled="recording === null || pending"
      data-testid="transport-recording" @click="toggle"
    >
      <IconPlayerStop v-if="recording?.is_active" :size="16" aria-hidden="true" />
      <IconCircleFilled v-else :size="12" aria-hidden="true" />
      {{ recording?.is_active ? 'Stop recording' : 'Start recording' }}
    </button>
    <form v-if="recording?.is_active" class="transport-recording__mark" @submit.prevent="void add_marker()">
      <input v-model="label" maxlength="200" placeholder="Marker text" aria-label="Marker text" data-testid="marker-label">
      <button type="submit" :disabled="label.trim() === ''" data-testid="add-marker">Add marker</button>
    </form>
    <span v-if="error" role="alert">{{ error }}</span>
  </div>
</template>

<script setup lang="ts">
// External
import { IconCircleFilled, IconPlayerStop } from '@tabler/icons-vue';
import { ref } from 'vue';

// Ours
import { use_session_recording } from '../composables/use_session_recording';

const props = defineProps<{ session_id: string }>();
const { recording, pending, error, toggle, mark } = use_session_recording(() => props.session_id);
const label = ref('');

async function add_marker(): Promise<void> {
    if (await mark(label.value)) label.value = '';
}
</script>

<style scoped>
.transport-recording { display: inline-flex; gap: 0.4rem; align-items: center; }
.transport-recording__mark { display: inline-flex; gap: 0.3rem; }
.transport-recording input { width: 9rem; font: inherit; }
.transport-recording button {
  display: inline-flex; gap: 0.3rem; align-items: center; padding: 0.35rem 0.5rem;
  border: 1px solid var(--p-content-border-color); border-radius: 0.25rem; background: var(--p-content-background);
  color: inherit; font: inherit; cursor: pointer;
}
.transport-recording button:disabled { opacity: 0.55; cursor: default; }
.transport-recording svg { color: #ff9c9c; }
</style>
